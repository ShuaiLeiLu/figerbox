const { setTimeout: delay } = require('node:timers/promises');

class DesktopBridge {
  constructor(browser) {
    this.browser = browser;
    this.connection = null;
  }

  update(backendUrl, token) {
    if (this.connection?.backendUrl === backendUrl && this.connection.token === token) return;
    this.stop();
    if (!token) return;
    const { hostname } = new URL(backendUrl);
    // A shared remote backend must not select a desktop on somebody else's computer.
    if (!['127.0.0.1', 'localhost', '[::1]'].includes(hostname)) return;

    const connection = { backendUrl, token, controller: new AbortController() };
    this.connection = connection;
    void this.listen(connection);
  }

  stop() {
    this.connection?.controller.abort();
    this.connection = null;
  }

  async listen({ backendUrl, token, controller }) {
    const { signal } = controller;
    const headers = { Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' };

    while (!signal.aborted) {
      try {
        const response = await fetch(`${backendUrl}/internal/desktop/commands`, {
          method: 'POST',
          headers,
          body: JSON.stringify({ windows: this.browser.getOpenedWindows() }),
          redirect: 'error',
          signal,
        });
        const connectionId = response.headers.get('x-desktop-connection-id');
        if (!response.ok || !connectionId) {
          await response.body?.cancel();
          // Login will supply a new session if this one is expired or has no permission.
          if (response.status === 401 || response.status === 403) return;
          throw new Error('桌面连接尚未就绪');
        }

        let buffered = '';
        for await (const chunk of response.body.pipeThrough(new TextDecoderStream())) {
          buffered += chunk;
          let newline;
          while ((newline = buffered.indexOf('\n')) !== -1) {
            const frame = JSON.parse(buffered.slice(0, newline));
            buffered = buffered.slice(newline + 1);
            if (frame.request_id && !signal.aborted) {
              void this.reply(backendUrl, headers, signal, connectionId, frame);
            }
          }
        }
      } catch {
        // The backend may be restarting. Reconnect with the current window snapshot.
      }
      await delay(1000, undefined, { signal }).catch(() => {});
    }
  }

  async reply(backendUrl, headers, signal, connectionId, frame) {
    const reply = { connectionId, requestId: frame.request_id };
    try {
      reply.value = await this.execute(frame);
      reply.success = true;
    } catch (error) {
      reply.success = false;
      reply.error = String(error?.message || error);
    }
    try {
      const response = await fetch(`${backendUrl}/internal/desktop/reply`, {
        method: 'POST',
        headers,
        body: JSON.stringify(reply),
        redirect: 'error',
        signal: AbortSignal.any([signal, AbortSignal.timeout(10000)]),
      });
      await response.body?.cancel();
    } catch {
      // A response belongs only to the connection that received the command.
    }
  }

  async execute({ operation, id, ids, args, layout, orderBy }) {
    switch (operation) {
      case 'open':
        return this.browser.openBrowser(id, args);
      case 'batchOpen':
        return this.browser.batchOpenBrowsers(ids);
      case 'stopOpening':
        return this.browser.stopOpeningBrowser(id);
      case 'close':
        return this.browser.closeBrowser(id);
      case 'closeMany': {
        const results = await Promise.allSettled(ids.map((id) => this.browser.closeBrowser(id)));
        const failure = results.find((result) => result.status === 'rejected');
        if (failure) throw failure.reason;
        return {};
      }
      case 'bringToFront':
        return this.browser.bringToFront(id);
      case 'arrangeCustom':
        return this.browser.arrangeCustom(layout);
      case 'arrangeFlexable':
        return this.browser.arrangeFlexable([], orderBy, ids);
      default:
        throw new Error('不支持的桌面窗口操作');
    }
  }
}

module.exports = { DesktopBridge };
