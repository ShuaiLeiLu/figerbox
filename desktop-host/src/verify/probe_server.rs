use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

/// Embedded pure-Rust local HTTP probe server for deterministic offline browser verification.
pub struct ProbeServer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl ProbeServer {
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = thread::Builder::new()
            .name("fb-verify-probe".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let _ = thread::spawn(move || {
                                let _ = handle_probe_conn(stream);
                            });
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(12));
                        }
                        Err(_) => break,
                    }
                }
            })?;
        Ok(Self {
            port,
            stop,
            handle: Some(handle),
        })
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }
}

impl Drop for ProbeServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> io::Result<(String, String, BTreeMap<String, String>)> {
    stream.set_read_timeout(Some(Duration::from_secs(4)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    let n = reader.read_line(&mut request_line)?;
    if n == 0 {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "empty request"));
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();

    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        let bytes = reader.read_line(&mut line)?;
        if bytes == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    Ok((method, path, headers))
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    resp.push_str("\r\n");
    stream.write_all(resp.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

const ACCEPT_CH_VALUE: &str = "Sec-CH-UA, Sec-CH-UA-Mobile, Sec-CH-UA-Platform, Sec-CH-UA-Platform-Version, Sec-CH-UA-Arch, Sec-CH-UA-Bitness, Sec-CH-UA-Full-Version-List, Sec-CH-UA-Model";

fn handle_probe_conn(mut stream: TcpStream) -> io::Result<()> {
    let (_method, raw_path, headers) = read_http_request(&mut stream)?;
    let path = raw_path.split('?').next().unwrap_or("/");
    let ch_headers = [("Accept-CH", ACCEPT_CH_VALUE)];

    match path {
        "/headers" => {
            let body = serde_json::to_vec(&json!({ "headers": headers }))
                .map_err(io::Error::other)?;
            write_http_response(&mut stream, "200 OK", "application/json; charset=utf-8", &ch_headers, &body)
        }
        "/probe.html" => write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            &ch_headers,
            PROBE_HTML.as_bytes(),
        ),
        "/iframe.html" => write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            &ch_headers,
            IFRAME_HTML.as_bytes(),
        ),
        "/worker.js" => write_http_response(
            &mut stream,
            "200 OK",
            "application/javascript; charset=utf-8",
            &[],
            WORKER_JS.as_bytes(),
        ),
        "/shared-worker.js" => write_http_response(
            &mut stream,
            "200 OK",
            "application/javascript; charset=utf-8",
            &[],
            SHARED_WORKER_JS.as_bytes(),
        ),
        "/stealth.html" => write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            &ch_headers,
            STEALTH_HTML.as_bytes(),
        ),
        "/behavior.html" => write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            &[],
            BEHAVIOR_HTML.as_bytes(),
        ),
        "/proxy-echo" => {
            let body = serde_json::to_vec(&json!({
                "viaAuthProxy": false,
                "directLoopback": true,
                "path": path,
            }))
            .map_err(io::Error::other)?;
            write_http_response(&mut stream, "200 OK", "application/json; charset=utf-8", &[], &body)
        }
        _ => write_http_response(
            &mut stream,
            "404 Not Found",
            "text/plain; charset=utf-8",
            &[],
            b"not found",
        ),
    }
}

/// Embedded authenticating HTTP proxy for verifying FingerBox's loopback `proxy_relay::Relay`
/// keeps credentials out of Chromium's command line while still forwarding authenticated requests.
pub struct TestAuthProxy {
    port: u16,
    expected_auth: String,
    auth_hits: Arc<AtomicUsize>,
    reject_hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl TestAuthProxy {
    pub fn start(username: &str, password: &str) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let expected_auth = format!("Basic {}", B64.encode(format!("{username}:{password}")));
        let expected_clone = expected_auth.clone();
        let auth_hits = Arc::new(AtomicUsize::new(0));
        let reject_hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));

        let hits_ok = Arc::clone(&auth_hits);
        let hits_err = Arc::clone(&reject_hits);
        let flag = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .name("fb-verify-auth-proxy".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let expected = expected_clone.clone();
                            let ok_cnt = Arc::clone(&hits_ok);
                            let err_cnt = Arc::clone(&hits_err);
                            let _ = thread::spawn(move || {
                                let Ok((method, target, headers)) = read_http_request(&mut stream) else {
                                    return;
                                };
                                let provided = headers
                                    .get("proxy-authorization")
                                    .map(String::as_str)
                                    .unwrap_or("");
                                if provided != expected {
                                    err_cnt.fetch_add(1, Ordering::Relaxed);
                                    let _ = write_http_response(
                                        &mut stream,
                                        "407 Proxy Authentication Required",
                                        "text/plain; charset=utf-8",
                                        &[("Proxy-Authenticate", "Basic realm=\"fingerbox-verify\"")],
                                        b"proxy auth required",
                                    );
                                    return;
                                }
                                ok_cnt.fetch_add(1, Ordering::Relaxed);
                                let body = serde_json::to_vec(&json!({
                                    "viaAuthProxy": true,
                                    "authVerified": true,
                                    "method": method,
                                    "target": target,
                                }))
                                .unwrap_or_else(|_| b"{}".to_vec());
                                let _ = write_http_response(
                                    &mut stream,
                                    "200 OK",
                                    "application/json; charset=utf-8",
                                    &[("Access-Control-Allow-Origin", "*")],
                                    &body,
                                );
                            });
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(12));
                        }
                        Err(_) => break,
                    }
                }
            })?;

        Ok(Self {
            port,
            expected_auth,
            auth_hits,
            reject_hits,
            stop,
            handle: Some(handle),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn auth_hits(&self) -> usize {
        self.auth_hits.load(Ordering::Relaxed)
    }

    #[allow(dead_code)]
    pub fn reject_hits(&self) -> usize {
        self.reject_hits.load(Ordering::Relaxed)
    }

    #[allow(dead_code)]
    pub fn expected_auth(&self) -> &str {
        &self.expected_auth
    }
}

impl Drop for TestAuthProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

const WORKER_JS: &str = r#"
self.onmessage = () => {
  let tz = '';
  try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || ''; } catch (e) {}
  let uaData = null;
  try {
    if (navigator.userAgentData) {
      uaData = {
        platform: navigator.userAgentData.platform || '',
        mobile: !!navigator.userAgentData.mobile,
        brands: navigator.userAgentData.brands || [],
      };
    }
  } catch (e) {}
  self.postMessage({
    userAgent: navigator.userAgent || '',
    platform: navigator.platform || '',
    language: navigator.language || '',
    languages: Array.from(navigator.languages || []),
    hardwareConcurrency: navigator.hardwareConcurrency || 0,
    deviceMemory: navigator.deviceMemory || null,
    webdriver: !!navigator.webdriver,
    timezone: tz,
    userAgentData: uaData,
  });
};
"#;

const SHARED_WORKER_JS: &str = r#"
self.onconnect = (event) => {
  const port = event.ports[0];
  let tz = '';
  try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || ''; } catch (e) {}
  port.postMessage({
    userAgent: navigator.userAgent || '',
    platform: navigator.platform || '',
    language: navigator.language || '',
    languages: Array.from(navigator.languages || []),
    hardwareConcurrency: navigator.hardwareConcurrency || 0,
    webdriver: !!navigator.webdriver,
    timezone: tz,
  });
};
"#;

const IFRAME_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"></head><body>
<script>
(function() {
  let tz = '';
  try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || ''; } catch (e) {}
  parent.postMessage({
    __fbIframeProbe: true,
    userAgent: navigator.userAgent || '',
    platform: navigator.platform || '',
    language: navigator.language || '',
    languages: Array.from(navigator.languages || []),
    hardwareConcurrency: navigator.hardwareConcurrency || 0,
    webdriver: !!navigator.webdriver,
    timezone: tz,
  }, '*');
})();
</script>
</body></html>
"#;

const PROBE_HTML: &str = r#"<!doctype html>
<html>
<head>
  <meta charset="utf-8">
  <title>FingerBox Fingerprint Probe</title>
  <style>
    body { font-family: Arial, sans-serif; margin: 16px; }
    .rect-box { display: inline-block; font-size: 17.3px; letter-spacing: 0.37px; transform: scale(1.013); padding: 3.5px 7.2px; }
  </style>
</head>
<body>
  <div id="rect-probe" class="rect-box">FingerBox-ClientRects-Probe-0123456789-中文测试</div>
  <iframe id="probe-iframe" src="/iframe.html" style="width:1px;height:1px;border:0"></iframe>
<script>
(function() {
  function fnv1a(str) {
    let h = 2166136261 >>> 0;
    for (let i = 0; i < str.length; i++) {
      h ^= str.charCodeAt(i);
      h = Math.imul(h, 16777619) >>> 0;
    }
    return ('00000000' + h.toString(16)).slice(-8);
  }

  function hashBytes(arr) {
    let h = 2166136261 >>> 0;
    for (let i = 0; i < arr.length; i++) {
      h ^= arr[i] & 0xff;
      h = Math.imul(h, 16777619) >>> 0;
    }
    return ('00000000' + h.toString(16)).slice(-8);
  }

  function probeCanvas() {
    try {
      const c = document.createElement('canvas');
      c.width = 240; c.height = 64;
      const ctx = c.getContext('2d');
      ctx.fillStyle = '#f2f4f8';
      ctx.fillRect(0, 0, 240, 64);
      const grad = ctx.createLinearGradient(0, 0, 240, 64);
      grad.addColorStop(0, '#2563eb');
      grad.addColorStop(1, '#10b981');
      ctx.fillStyle = grad;
      ctx.beginPath();
      ctx.arc(44, 32, 20, 0, Math.PI * 2);
      ctx.fill();
      ctx.font = '16px sans-serif';
      ctx.fillStyle = '#111827';
      ctx.fillText('FingerBox Probe 123', 74, 38);
      const dataUrl = c.toDataURL('image/png');
      const imgData = ctx.getImageData(0, 0, 240, 64).data;

      // Solid-fill purity check (detects crude full-frame pixel noise)
      const sc = document.createElement('canvas');
      sc.width = 32; sc.height = 32;
      const sctx = sc.getContext('2d');
      sctx.fillStyle = 'rgb(120, 140, 160)';
      sctx.fillRect(0, 0, 32, 32);
      const sd = sctx.getImageData(0, 0, 32, 32).data;
      let solidDiff = 0;
      for (let i = 0; i < sd.length; i += 4) {
        if (sd[i] !== 120 || sd[i + 1] !== 140 || sd[i + 2] !== 160 || sd[i + 3] !== 255) {
          solidDiff++;
        }
      }
      return {
        dataUrlHash: fnv1a(dataUrl),
        pixelHash: hashBytes(imgData),
        solidExact: solidDiff === 0,
        solidDiffPixels: solidDiff,
      };
    } catch (e) {
      return { error: String(e) };
    }
  }

  function probeWebGL() {
    try {
      const c = document.createElement('canvas');
      c.width = 128; c.height = 128;
      const gl = c.getContext('webgl2') || c.getContext('webgl') || c.getContext('experimental-webgl');
      if (!gl) return { supported: false };
      const dbg = gl.getExtension('WEBGL_debug_renderer_info');
      const unmaskedVendor = dbg ? String(gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) || '') : '';
      const unmaskedRenderer = dbg ? String(gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) || '') : '';
      gl.clearColor(0.2, 0.4, 0.6, 1.0);
      gl.clear(gl.COLOR_BUFFER_BIT);
      const vs = gl.createShader(gl.VERTEX_SHADER);
      gl.shaderSource(vs, 'attribute vec2 p; void main(){ gl_Position = vec4(p, 0.0, 1.0); }');
      gl.compileShader(vs);
      const fs = gl.createShader(gl.FRAGMENT_SHADER);
      gl.shaderSource(fs, 'precision mediump float; void main(){ gl_FragColor = vec4(0.85, 0.35, 0.25, 1.0); }');
      gl.compileShader(fs);
      const prog = gl.createProgram();
      gl.attachShader(prog, vs); gl.attachShader(prog, fs); gl.linkProgram(prog); gl.useProgram(prog);
      const buf = gl.createBuffer();
      gl.bindBuffer(gl.ARRAY_BUFFER, buf);
      gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-0.7,-0.6, 0.8,-0.5, 0.1,0.75]), gl.STATIC_DRAW);
      const loc = gl.getAttribLocation(prog, 'p');
      gl.enableVertexAttribArray(loc);
      gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
      const pixels = new Uint8Array(128 * 128 * 4);
      gl.readPixels(0, 0, 128, 128, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
      return {
        supported: true,
        vendor: String(gl.getParameter(gl.VENDOR) || ''),
        renderer: String(gl.getParameter(gl.RENDERER) || ''),
        unmaskedVendor,
        unmaskedRenderer,
        pixelHash: hashBytes(pixels),
      };
    } catch (e) {
      return { supported: false, error: String(e) };
    }
  }

  async function probeWebGPU() {
    try {
      if (!navigator.gpu || !navigator.gpu.requestAdapter) return { supported: false };
      const adapter = await navigator.gpu.requestAdapter();
      if (!adapter) return { supported: false };
      const info = adapter.info || (adapter.requestAdapterInfo ? await adapter.requestAdapterInfo() : null) || {};
      return {
        supported: true,
        vendor: String(info.vendor || ''),
        architecture: String(info.architecture || ''),
        device: String(info.device || ''),
        description: String(info.description || ''),
      };
    } catch (e) {
      return { supported: false, error: String(e) };
    }
  }

  async function probeAudio() {
    try {
      const AC = window.OfflineAudioContext || window.webkitOfflineAudioContext;
      if (!AC) return { supported: false };
      const ctx = new AC(1, 4410, 44100);
      const osc = ctx.createOscillator();
      osc.type = 'triangle';
      osc.frequency.setValueAtTime(10000, ctx.currentTime);
      const comp = ctx.createDynamicsCompressor();
      comp.threshold.setValueAtTime(-50, ctx.currentTime);
      comp.knee.setValueAtTime(40, ctx.currentTime);
      comp.ratio.setValueAtTime(12, ctx.currentTime);
      osc.connect(comp);
      comp.connect(ctx.destination);
      osc.start(0);
      const buf = await ctx.startRendering();
      const ch = buf.getChannelData(0);
      let acc = '';
      for (let i = 1000; i < 1200; i++) acc += ch[i].toFixed(7) + ',';

      // Silence purity check
      const sctx = new AC(1, 256, 44100);
      const sbuf = await sctx.startRendering();
      const sch = sbuf.getChannelData(0);
      let maxSilence = 0;
      for (let i = 0; i < sch.length; i++) maxSilence = Math.max(maxSilence, Math.abs(sch[i]));

      return {
        supported: true,
        hash: fnv1a(acc),
        silenceExact: maxSilence === 0,
        maxSilence,
      };
    } catch (e) {
      return { supported: false, error: String(e) };
    }
  }

  function probeClientRects() {
    const el = document.getElementById('rect-probe');
    const r = el.getBoundingClientRect();
    const sig = [r.x, r.y, r.width, r.height, r.top, r.left, r.right, r.bottom]
      .map(v => Number(v).toFixed(6))
      .join('|');
    return {
      width: r.width,
      height: r.height,
      hash: fnv1a(sig),
      sig,
    };
  }

  async function probeWebRTC() {
    const candidates = [];
    const privateIps = [];
    const ipv4Re = /\b((?:10\.\d{1,3}\.\d{1,3}\.\d{1,3})|(?:192\.168\.\d{1,3}\.\d{1,3})|(?:172\.(?:1[6-9]|2\d|3[0-1])\.\d{1,3}\.\d{1,3}))\b/g;
    try {
      const pc = new RTCPeerConnection({ iceServers: [] });
      pc.createDataChannel('fb-verify');
      await new Promise((resolve) => {
        const timer = setTimeout(resolve, 1200);
        pc.onicecandidate = (ev) => {
          if (!ev.candidate) {
            clearTimeout(timer);
            resolve();
            return;
          }
          const c = ev.candidate.candidate || '';
          candidates.push(c);
          let m;
          while ((m = ipv4Re.exec(c)) !== null) {
            if (!privateIps.includes(m[1])) privateIps.push(m[1]);
          }
        };
        pc.createOffer().then(o => pc.setLocalDescription(o)).catch(() => {
          clearTimeout(timer);
          resolve();
        });
      });
      pc.close();
    } catch (e) {
      return { error: String(e), candidates, privateIps };
    }
    return { candidates, privateIps };
  }

  function probeWorker() {
    return new Promise((resolve) => {
      try {
        const w = new Worker('/worker.js');
        const t = setTimeout(() => { w.terminate(); resolve({ error: 'timeout' }); }, 2500);
        w.onmessage = (e) => { clearTimeout(t); w.terminate(); resolve(e.data); };
        w.onerror = (e) => { clearTimeout(t); w.terminate(); resolve({ error: String(e.message || e) }); };
        w.postMessage('go');
      } catch (e) {
        resolve({ error: String(e) });
      }
    });
  }

  function probeSharedWorker() {
    return new Promise((resolve) => {
      if (typeof SharedWorker === 'undefined') return resolve({ unsupported: true });
      try {
        const sw = new SharedWorker('/shared-worker.js');
        const t = setTimeout(() => resolve({ error: 'timeout' }), 2500);
        sw.port.onmessage = (e) => { clearTimeout(t); resolve(e.data); };
        sw.port.start();
      } catch (e) {
        resolve({ error: String(e) });
      }
    });
  }

  let iframePromiseResolve;
  const iframePromise = new Promise((resolve) => {
    iframePromiseResolve = resolve;
    setTimeout(() => resolve({ error: 'timeout' }), 2500);
  });
  window.addEventListener('message', (ev) => {
    if (ev.data && ev.data.__fbIframeProbe) iframePromiseResolve(ev.data);
  });

  // Storage helpers for cross-profile isolation verification
  window.__fbWriteStorage = async function(marker) {
    document.cookie = 'fb_iso=' + encodeURIComponent(marker) + '; path=/; max-age=86400';
    localStorage.setItem('fb_iso', marker);
    await new Promise((resolve, reject) => {
      const req = indexedDB.open('fb_verify_db', 1);
      req.onupgradeneeded = () => req.result.createObjectStore('kv');
      req.onsuccess = () => {
        const tx = req.result.transaction('kv', 'readwrite');
        tx.objectStore('kv').put(marker, 'iso');
        tx.oncomplete = () => { req.result.close(); resolve(); };
        tx.onerror = () => { req.result.close(); reject(tx.error); };
      };
      req.onerror = () => reject(req.error);
    });
    if (window.caches) {
      const cache = await caches.open('fb_verify_cache');
      await cache.put('/iso-marker', new Response(marker));
    }
    return { written: marker };
  };

  window.__fbReadStorage = async function() {
    const cookieMatch = document.cookie.match(/(?:^|;\s*)fb_iso=([^;]+)/);
    const cookieVal = cookieMatch ? decodeURIComponent(cookieMatch[1]) : null;
    const lsVal = localStorage.getItem('fb_iso');
    let idbVal = null;
    try {
      idbVal = await new Promise((resolve) => {
        const req = indexedDB.open('fb_verify_db', 1);
        req.onupgradeneeded = () => req.result.createObjectStore('kv');
        req.onsuccess = () => {
          const tx = req.result.transaction('kv', 'readonly');
          const getReq = tx.objectStore('kv').get('iso');
          getReq.onsuccess = () => { const v = getReq.result ?? null; req.result.close(); resolve(v); };
          getReq.onerror = () => { req.result.close(); resolve(null); };
        };
        req.onerror = () => resolve(null);
      });
    } catch (e) {}
    let cacheVal = null;
    try {
      if (window.caches) {
        const cache = await caches.open('fb_verify_cache');
        const resp = await cache.match('/iso-marker');
        if (resp) cacheVal = await resp.text();
      }
    } catch (e) {}
    return { cookie: cookieVal, localStorage: lsVal, indexedDB: idbVal, cacheStorage: cacheVal };
  };

  document.addEventListener('fb-storage-write', async () => {
    const marker = document.documentElement.dataset.fbWriteMarker || '';
    try {
      const res = await window.__fbWriteStorage(marker);
      document.documentElement.dataset.fbStorageWrite = JSON.stringify(res);
    } catch (e) {
      document.documentElement.dataset.fbStorageWrite = JSON.stringify({ error: String(e) });
    }
  });

  document.addEventListener('fb-storage-read', async () => {
    try {
      const res = await window.__fbReadStorage();
      document.documentElement.dataset.fbStorageRead = JSON.stringify(res);
    } catch (e) {
      document.documentElement.dataset.fbStorageRead = JSON.stringify({ error: String(e) });
    }
  });

  document.addEventListener('fb-fetch-url', async () => {
    const targetUrl = document.documentElement.dataset.fbFetchTarget || '';
    try {
      const resp = await fetch(targetUrl, { cache: 'no-store' });
      const text = await resp.text();
      document.documentElement.dataset.fbFetchResult = JSON.stringify({ status: resp.status, body: text });
    } catch (e) {
      document.documentElement.dataset.fbFetchResult = JSON.stringify({ error: String(e) });
    }
  });

  (async function run() {
    let httpHeaders = {};
    try {
      const resp = await fetch('/headers', { cache: 'no-store' });
      const data = await resp.json();
      httpHeaders = data.headers || {};
    } catch (e) {}

    let uaData = null;
    try {
      if (navigator.userAgentData) {
        const high = await navigator.userAgentData.getHighEntropyValues([
          'platform', 'platformVersion', 'architecture', 'bitness', 'fullVersionList', 'model'
        ]);
        uaData = {
          platform: navigator.userAgentData.platform || '',
          mobile: !!navigator.userAgentData.mobile,
          brands: navigator.userAgentData.brands || [],
          high,
        };
      }
    } catch (e) {}

    let tz = '';
    try { tz = Intl.DateTimeFormat().resolvedOptions().timeZone || ''; } catch (e) {}

    const [worker, sharedWorker, iframe, webgpu, audio, webrtc] = await Promise.all([
      probeWorker(),
      probeSharedWorker(),
      iframePromise,
      probeWebGPU(),
      probeAudio(),
      probeWebRTC(),
    ]);

    const probeData = {
      main: {
        userAgent: navigator.userAgent || '',
        platform: navigator.platform || '',
        language: navigator.language || '',
        languages: Array.from(navigator.languages || []),
        hardwareConcurrency: navigator.hardwareConcurrency || 0,
        deviceMemory: navigator.deviceMemory || null,
        webdriver: !!navigator.webdriver,
        timezone: tz,
        screen: {
          width: screen.width,
          height: screen.height,
          availWidth: screen.availWidth,
          availHeight: screen.availHeight,
          colorDepth: screen.colorDepth,
          dpr: window.devicePixelRatio,
        },
        userAgentData: uaData,
      },
      httpHeaders,
      iframe,
      worker,
      sharedWorker,
      canvas: probeCanvas(),
      webgl: probeWebGL(),
      webgpu,
      audio,
      clientRects: probeClientRects(),
      webrtc,
    };
    window.__FB_PROBE_DATA = probeData;
    document.documentElement.dataset.fbProbe = JSON.stringify(probeData);
    window.__FB_PROBE_DONE = true;
  })();
})();
</script>
</body>
</html>
"#;

const STEALTH_HTML: &str = r#"<!doctype html>
<html>
<head>
  <meta charset="utf-8">
  <title>FingerBox Stealth & CDP Trap</title>
  <style>
    body { font-family: system-ui, sans-serif; padding: 24px; min-height: 2200px; }
    button, input { font-size: 15px; padding: 10px 14px; margin: 8px 6px; }
  </style>
</head>
<body>
  <h1>FingerBox CDP Stealth Trap</h1>
  <div>
    <input id="stealth-input" type="text" placeholder="Type stealth text" />
    <button id="stealth-btn" type="button">Confirm Action</button>
    <button id="save-draft-btn" type="button">Save draft</button>
    <button id="publish-btn" type="button">Publish Now</button>
  </div>
  <div id="stealth-status">idle</div>
<script>
(function() {
  const initialGlobals = new Set(Object.getOwnPropertyNames(window));
  const traps = {
    webdriver: !!navigator.webdriver,
    prepareStackTraceHits: 0,
    consoleGetterHits: 0,
    cdcGlobals: [],
    untrustedEvents: 0,
    trustedEvents: 0,
    clickCount: 0,
    inputValue: '',
    scrollEvents: 0,
    fnToStringIntact: false,
    newGlobalsAfterLoad: [],
    injectedDomNodes: 0,
  };

  // 1. Error.prepareStackTrace side-channel trap (triggered if CDP calls Runtime.enable)
  const origPrepare = Error.prepareStackTrace;
  try {
    Error.prepareStackTrace = function(err, stack) {
      traps.prepareStackTraceHits++;
      return origPrepare ? origPrepare(err, stack) : String(err);
    };
    const probeErr = new Error('fb_runtime_enable_probe');
    console.debug(probeErr);
  } catch (e) {}

  // 2. console object getter preview trap (triggered by eager DevTools object preview)
  try {
    const obj = {};
    Object.defineProperty(obj, 'leak', {
      enumerable: true,
      get() {
        traps.consoleGetterHits++;
        return 'leaked';
      },
    });
    console.debug(obj);
  } catch (e) {}

  // 3. Function.prototype.toString native integrity check
  try {
    const s = Function.prototype.toString.call(navigator.permissions.query);
    traps.fnToStringIntact = s.includes('[native code]');
  } catch (e) {}

  // 4. Scan for chromedriver/selenium/automation globals
  for (const k of Object.getOwnPropertyNames(window)) {
    if (/^(\$cdc_|__webdriver|__selenium|__driver|domAutomation)/i.test(k)) {
      traps.cdcGlobals.push(k);
    }
  }
  for (const k of Object.getOwnPropertyNames(document)) {
    if (/^(\$cdc_|__webdriver|__selenium|__driver)/i.test(k)) {
      traps.cdcGlobals.push('document.' + k);
    }
  }

  const recordEvent = (ev) => {
    if (ev.isTrusted) traps.trustedEvents++;
    else traps.untrustedEvents++;
  };

  const btn = document.getElementById('stealth-btn');
  const inp = document.getElementById('stealth-input');
  const st = document.getElementById('stealth-status');
  btn.addEventListener('click', (ev) => {
    recordEvent(ev);
    traps.clickCount++;
    st.textContent = 'clicked:' + traps.clickCount;
  });
  inp.addEventListener('keydown', recordEvent);
  inp.addEventListener('input', (ev) => {
    recordEvent(ev);
    traps.inputValue = inp.value;
  });
  window.addEventListener('wheel', (ev) => {
    recordEvent(ev);
    traps.scrollEvents++;
  }, { passive: true });

  const baselineNodeCount = document.querySelectorAll('*').length;

  window.__fbGetStealthReport = function() {
    const currentGlobals = Object.getOwnPropertyNames(window);
    traps.newGlobalsAfterLoad = currentGlobals.filter(
      (k) => !initialGlobals.has(k) && k !== '__fbGetStealthReport' && k !== '__FB_STEALTH_TRAPS'
    );
    traps.injectedDomNodes = Math.max(0, document.querySelectorAll('*').length - baselineNodeCount);
    traps.webdriver = !!navigator.webdriver;
    traps.inputValue = inp.value;
    return traps;
  };
  document.addEventListener('fb-flush-stealth', () => {
    document.documentElement.dataset.fbStealth = JSON.stringify(window.__fbGetStealthReport());
  });
  window.__FB_STEALTH_TRAPS = traps;
})();
</script>
</body>
</html>
"#;

const BEHAVIOR_HTML: &str = r#"<!doctype html>
<html>
<head>
  <meta charset="utf-8">
  <title>FingerBox Biometrics Telemetry Fixture</title>
  <style>
    body { font-family: system-ui, sans-serif; margin: 0; padding: 32px; height: 3200px; }
    #bio-target {
      width: 220px; height: 54px; font-size: 16px;
      margin: 40px 0 24px 80px; cursor: pointer;
    }
    #bio-input {
      display: block; width: 320px; height: 38px;
      margin-left: 80px; font-size: 15px; padding: 4px 10px;
    }
  </style>
</head>
<body>
  <button id="bio-target" type="button">Biometric Target</button>
  <input id="bio-input" type="text" placeholder="Biometric Typing Target" />
<script>
(function() {
  const bio = {
    moves: [],
    clicks: [],
    keys: [],
    wheels: [],
    pasteCount: 0,
    untrustedCount: 0,
    totalEvents: 0,
    buttonRect: null,
  };

  function trackTrust(ev) {
    bio.totalEvents++;
    if (!ev.isTrusted) bio.untrustedCount++;
  }

  window.addEventListener('pointermove', (ev) => {
    trackTrust(ev);
    bio.moves.push({ x: ev.clientX, y: ev.clientY, t: performance.now(), trusted: !!ev.isTrusted });
  }, { passive: true });

  const btn = document.getElementById('bio-target');
  btn.addEventListener('mousedown', (ev) => {
    trackTrust(ev);
    const r = btn.getBoundingClientRect();
    bio.buttonRect = { left: r.left, top: r.top, right: r.right, bottom: r.bottom, width: r.width, height: r.height };
    bio.clicks.push({ x: ev.clientX, y: ev.clientY, t: performance.now(), trusted: !!ev.isTrusted });
  });

  const inp = document.getElementById('bio-input');
  inp.addEventListener('keydown', (ev) => {
    trackTrust(ev);
    bio.keys.push({ key: ev.key, t: performance.now(), trusted: !!ev.isTrusted });
  });
  inp.addEventListener('paste', () => { bio.pasteCount++; });

  window.addEventListener('wheel', (ev) => {
    trackTrust(ev);
    bio.wheels.push({ dx: ev.deltaX, dy: ev.deltaY, t: performance.now(), trusted: !!ev.isTrusted });
  }, { passive: true });

  window.__FB_BIO = bio;
  window.__fbGetBioReport = () => ({
    ...bio,
    inputValue: inp.value,
  });
  document.addEventListener('fb-flush-bio', () => {
    document.documentElement.dataset.fbBio = JSON.stringify(window.__fbGetBioReport());
  });
})();
</script>
</body>
</html>
"#;
