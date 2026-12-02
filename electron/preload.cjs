const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('bitElectron', {
  getBackendUrl: () => ipcRenderer.invoke('get-backend-url'),
  getBackendPort: () => ipcRenderer.invoke('get-backend-port'),
  setBackendUrl: (url) => ipcRenderer.invoke('set-backend-url', url),
  setAuthToken: (token) => ipcRenderer.invoke('set-auth-token', token),
  minimize: () => ipcRenderer.send('win-minimize'),
  toggleMaximize: () => ipcRenderer.send('win-toggle-maximize'),
  close: () => ipcRenderer.send('win-close'),
  selectDirectory: (defaultPath) => ipcRenderer.invoke('select-directory', defaultPath),
  selectFile: (defaultPath) => ipcRenderer.invoke('select-file', defaultPath),
  // Host Chromium GUI bridge (connects with Docker Rust backend)
  openBrowser: (id, args) => ipcRenderer.invoke('host-open-browser', id, args),
  batchOpenBrowsers: (ids) => ipcRenderer.invoke('host-batch-open-browsers', ids),
  stopOpeningBrowser: (id) => ipcRenderer.invoke('host-stop-opening-browser', id),
  closeBrowser: (id) => ipcRenderer.invoke('host-close-browser', id),
  closeAllBrowsers: () => ipcRenderer.invoke('host-close-all-browsers'),
  bringToFront: (id) => ipcRenderer.invoke('host-bring-to-front', id),
  clearCache: (ids, exceptExtensions) => ipcRenderer.invoke('host-clear-cache', ids, exceptExtensions),
  arrangeFlexable: (seqlist, orderBy) => ipcRenderer.invoke('host-arrange-flexable', seqlist, orderBy),
  arrangeCustom: (payload) => ipcRenderer.invoke('host-arrange-custom', payload),
  kernelStatus: () => ipcRenderer.invoke('host-kernel-status'),
  setKernelPath: (p) => ipcRenderer.invoke('host-kernel-set-path', p),
  downloadKernel: () => ipcRenderer.invoke('host-kernel-download'),
});
