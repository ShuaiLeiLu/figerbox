# 桌面 IPC、MCP 和客户端对外请求

源码定位使用 JavaScript 字符偏移。IPC 的主进程和预加载脚本是两个文件。页面成员通过回调变量间接转发时，已在回调列列出。

## 桌面 IPC

主进程与预加载合计 113 个按名称去重的字面量通道。预加载侧 112 个，其中 92 个发送或调用，20 个订阅。另有 1 个只在本轮主进程扫描中识别的名称（`rpa-browser-close`）。原 9 处单侧通道（8 处预加载“待核” + 1 处仅主进程）及 SSE 动态事件、7 项内部系统 HTTP 操作已完成 R02 静态补证，详见文末 [R02 桌面调用链、SSE 与内部系统操作补证](#r02-桌面调用链sse-与内部系统操作补证)。

| 通道 | 页面方法或回调 | 预加载操作 | 主进程观察 | 首个定位（预加载 / 主进程） |
| --- | --- | --- | --- | --- |
| `get-mac-address` | getMacAddress | invoke | handle | 6784 / 21476 |
| `get-ppt` | getPpt | invoke | handle | 6841 / 21521 |
| `get-webpage-zoom` | getWebpageZoom | invoke | handle | 6658 / 32451 |
| `set-webpage-zoom` | saveWebpageZoom | send | on | 6719 / 32497 |
| `get-global-configs` | getGlobalConfigs | invoke | handle | 7248 / 32545 |
| `save-sys-proxy-config` | saveSysProxyConfig | invoke | handle | 7521 / 32593 |
| `set-locale` | setLocale | send | on | 5713 / 41716 |
| `delete-cache-value` | deleteCacheValue | send | on | 5656 / 59222 |
| `user-logout` | userLogout | send | on、on | 6303 / 59278 |
| `user-login` | userLogin | send | on、on | 6256 / 59322 |
| `upload-extension-to-oss` | uploadExtensionToOss | invoke | handle | 6905 / 104994 |
| `update-extension-cloud-id` | updateExtensionCloudId | invoke | handle | 6993 / 105111 |
| `ensure-cloud-extensions-done` | ensureCloudExtensionsDone | invoke | handle | 7085 / 105178 |
| `update-google-extension` | updateGoogleExtension | invoke | handle | 7171 / 105236 |
| `get-rpa-logs` | getRpaLogs | invoke | handle | 6156 / 122455 |
| `save-browser-cache-dir` | saveBrowserCacheDir | send | on、on | 2679 / 129634 |
| `run-rpa-task` | runRpaTask | send | on | 5827 / 136323 |
| `stop-rpa-task` | stopRpaTask | send | on | 5880 / 136381 |
| `get-running-rpa-tasks` | getRunningRpaTasks | invoke | handle | 6024 / 136440 |
| `set-rpa-concurrent` | setRpaConcurrent | send | on | 6091 / 136496 |
| `rpa-browser-close` | — | — | on | — / 136670 |
| `update-rpa-schedule-job` | updateRpaScheduleJob | send | on | 5945 / 138704 |
| `reset-window-bounds-flexable` | resetWindowBoundsFlexable | invoke | handle | 3836 / 155764 |
| `mainwindow-close` | onMainwindowClose | on | send、send | 8649 / 187639 |
| `run-sync-tasks` | runSyncTasks | invoke | handle | 5463 / 238822 |
| `get-all-sync-tasks` | getAllSyncTasks | invoke | handle | 5528 / 238870 |
| `clear-all-sync-tasks` | clearAllSyncTasks | send | on | 5592 / 238927 |
| `update-download` | downloadUpdate | invoke | handle | 1762 / 317668 |
| `check-for-updates` | checkForUpdates | invoke | handle | 1894 / 317750 |
| `quit-and-install` | quitAndInstall | invoke | handle | 1827 / 317871 |
| `get-current-version` | getClientVerion | invoke | handle | 2039 / 317960 |
| `save-local-server-port` | saveServerPort | invoke | handle | 3150 / 494833 |
| `start-qunkong` | startQunkong | invoke | handle | 5352 / 497261 |
| `show-main-window` | showMainWindow | send | on | 2174 / 503167 |
| `minimize` | minimize | send | on | 1330 / 503435 |
| `toggle-maximize` | toggleMaximize | send | on | 1400 / 503479 |
| `app-quit` | appQuit | send | on | 1449 / 503561 |
| `open-by-default-browser` | openByDefaultBrowser | send | on | 1116 / 503821 |
| `get-opened` | getOpenedWindows | invoke | handle | 1283 / 503981 |
| `check-agent-status` | checkAgentStatus | invoke | handle | 2111 / 504044 |
| `close-all-browsers` | closeAllBrowsers | invoke | handle | 1568 / 504107 |
| `close-browsers` | closeBrowsers | send | on | 1501 / 504175 |
| `open-new-browser` | openBrowser | send | on | 847 / 504236 |
| `batch-open-browser` | batchOpenBrowser | send | on | 986 / 504288 |
| `reconnect-browser` | reconnect | send | on | 1047 / 504388 |
| `app-relaunch` | relaunch | send | on | 2317 / 504491 |
| `get-logs` | openSysLogDir | send | on | 2465 / 504557 |
| `get-browser-cache-dir` | getBrowserCacheDir | invoke | handle | 2525 / 504628 |
| `change-browser-cache-dir` | changeBrowserCacheDir | invoke | handle | 2604 / 504729 |
| `save-select-and-save-dir` | saveSelectAndSaveDir | send | on | 6582 / 504981 |
| `get-select-and-save-file-dir` | getSaveFileDir | invoke | handle | 6495 / 505041 |
| `download-extension` | downloadExtension | invoke | handle | 2759 / 505145 |
| `remove-extension` | removeExtension | invoke | handle | 2835 / 505251 |
| `exit-when-loading` | — | send | on | 737 / 505301 |
| `delete-browsers-cache` | deleteBrowsersCache | send | on | 2905 / 505354 |
| `clear-cache-without-extensions` | clearCacheWithoutExtensions | send | on | 2983 / 505456 |
| `get-local-server-port` | getLocalServerPort | invoke | handle | 3067 / 505518 |
| `change-server` | changeServer | invoke | handle | 7976 / 505568 |
| `save-auto-paste-delay` | saveAutoPasteDelay | invoke | handle | 3403 / 505615 |
| `get-auto-paste-delay` | getAutoPasteDelay | invoke | handle | 3479 / 505670 |
| `proxy-request` | proxyRequest | invoke | handle | 3548 / 505719 |
| `get-service-line` | getServiceLine | invoke | handle | 3613 / 506039 |
| `change-service-line` | changeServiceLine | send | on | 3676 / 506126 |
| `reset-window-bounds` | resetWindowBounds | invoke | handle | 3749 / 506190 |
| `get-window-bounds-config` | getWindowBoundsConfig | invoke | handle | 3927 / 506253 |
| `set-window-bounds-config` | saveWindowBoundsConfig | send | on | 4003 / 506307 |
| `set-open-at-login` | setOpenAtLogin | send | on | 4071 / 506363 |
| `get-open-at-login` | getOpenAtLogin | invoke | handle | 4138 / 506418 |
| `user-stoped-open-browser` | stopOpenBrowser | send | on | 4200 / 506465 |
| `hide-main-window` | hideMainWindow | send | on | 4267 / 506532 |
| `get-cache-clear-days` | getCacheClearDays | invoke | handle | 4334 / 506580 |
| `save-cache-clear-days` | saveCacheClearDays | invoke | handle | 4409 / 506630 |
| `cache-clear-by-days` | clearBrowserCacheByDays | invoke | handle | 4491 / 506685 |
| `save-performance-config` | savePerformanceConfig | send | on | 4561 / 506746 |
| `get-performance-config` | getPerformanceConfig | invoke | handle | 4640 / 506801 |
| `save-batch-open-interval` | saveBatchOpenInterval | send | on | 4713 / 506871 |
| `get-batch-open-interval` | getBatchOpenInterval | invoke | handle | 4793 / 506927 |
| `get-extension-info` | getExtensionInfo | invoke | handle | 4868 / 506980 |
| `save-local-extension` | saveLocalExtension | invoke | handle | 4941 / 507028 |
| `get-local-extension-list` | getLocalExtensionList | invoke | handle | 5020 / 507082 |
| `delete-local-extension` | deleteLocalExtension | invoke | handle | 5103 / 507136 |
| `toggle-local-extension-is-use` | toggleLocalExtensionIsUse | invoke | handle | 5193 / 507196 |
| `add-google-extension` | addGoogleExtension | invoke | handle | 5281 / 507263 |
| `check-chrome-updates` | checkForChromeUpdates | invoke | handle | 1968 / 507317 |
| `download-chrome` | downloadChrome | invoke | handle | 7449 / 507434 |
| `launch-automa` | launchAutoma | invoke | handle | 5772 / 507542 |
| `reopen-at-cur-pos` | reopenBrowsersAtCurPos | invoke | handle | 6424 / 507603 |
| `check-sys-proxy` | checkSysProxyStatus | invoke | handle | 7600 / 507658 |
| `repair-core-product` | repairCoreProduct | invoke | handle | 7671 / 507707 |
| `get-all-displays` | getDisplays | invoke | handle | 7739 / 507818 |
| `get-client-token` | getClientToken | invoke | handle | 7911 / 507930 |
| `reopen-browser` | onReopenBrowser | on | send | 8553 / 508044 |
| `opening-status` | onProgress | on | send、send | 8019 / 508165 |
| `window-opened` | onBrowserOpened | on | send | 8068 / 508530 |
| `window-closed` | onBrowserClosed | on | send | 8166 / 508594 |
| `stop-opening` | onStopOpening | on | send | 8602 / 508714 |
| `update-available` | onUpdateAvailable | on | send | 8218 / 508780 |
| `download-progress` | onDownloadProgress | on | send | 8269 / 508845 |
| `update-error` | onUpdateError | on | send | 8373 / 508937 |
| `update-applying` | onUpdateApply | on | send | 8420 / 508997 |
| `send-sync-task` | onSyncTaskFound | on | send | 8809 / 509140 |
| `sync-last-ip` | onSyncLastIp | on | send | 8466 / 509376 |
| `heart-beat` | onHeartbeat | on | send | 8513 / 509552 |
| `rpa-task-change` | onRpaTaskChange | on | send | 8858 / 509871 |
| `open-phone-browser` | openPhoneBrowser | invoke | 待核 | 918 / — |
| `save-to-tray-at-launch` | saveToTrayAtLaunch | invoke | 待核 | 7321 / — |
| `browser-opening` | onBrowserOpening | on | 待核 | 8116 / — |
| `update-downloaded` | onUpdateDownloaded | on | 待核 | 8321 / — |
| `get-token` | — | on | 待核 | 8696 / — |
| `get-bit-token` | — | send | 待核 | 8730 / — |
| `download-file-progress` | downloadFileProgress | on | BrowserWindow.send | 8904 / 507994 |
| `phone-browser-opneed` | onPhoneBrowserOpened | on | 待核 | 8961 / — |
| `phone-browser-closed` | onPhoneBrowserClosed | on | 待核 | 9016 / — |

## MCP

52 个具名注册。47 个直接复用已登记的 HTTP 处理函数，5 个标签工具按资源类型再分派。输入 Schema 与具体代码位置见 [mcp-tools.json](mcp-tools.json)。

| 工具 | 作用 | 共用处理函数的接口或分派 |
| --- | --- | --- |
| `cloudpc-list` | List Cloud Computers | POST /cloudpc/instance/list |
| `cloudpc-start` | Start Cloud Computer | POST /cloudpc/instance/start |
| `cloudpc-stop` | Stop Cloud Computer | POST /cloudpc/instance/stop |
| `cloudpc-restart` | Restart Cloud Computer | POST /cloudpc/instance/restart |
| `browser-open` | Open Browser | POST /browser/open |
| `browser-close` | Close Browser | POST /browser/close |
| `browser-close-all` | Close All Browsers | POST /browser/close/all |
| `browser-state-reset` | Reset Browser State | POST /browser/closing/reset |
| `browser-create` | Create Browser | POST /browser/add |
| `browser-update` | Update Browser | POST /browser/modify |
| `browser-update-batch` | Batch Update Browsers | POST /browser/update/partial |
| `browser-delete-batch` | Batch Delete Browsers | POST /browser/delete/ids |
| `browser-detail` | Get Browser Details | POST /browser/detail |
| `browser-list` | List Browsers | POST /browser/list |
| `browser-opened-ids` | List Opened Browser IDs | POST /browser/opened/ids |
| `browser-pids-all` | Get All Alive Browser Pids | POST /browser/pids/all |
| `browser-group-create` | Create Browser Group | POST /group/add |
| `browser-group-update` | Update Browser Group | POST /group/edit |
| `browser-group-delete` | Delete Browser Group | POST /group/delete |
| `browser-group-list` | List Browser Groups | POST /group/list |
| `browser-cache-clear` | Clear Browser Cache | POST /cache/clear |
| `browser-cache-clear-except-extensions` | Clear Browser Cache Except Extensions | POST /cache/clear/exceptExtensions |
| `browser-ports` | Get Browser Ports | POST /browser/ports |
| `browser-fingerprint-random` | Random Browser Fingerprint | POST /browser/fingerprint/random |
| `phone-open` | Open Cloud Phone | POST /phone/openphone |
| `phone-list` | List Phones | POST /phone/list |
| `phone-suspend` | Suspend Cloud Phone | POST /phone/suspend |
| `phone-shutdown` | Shut Down Cloud Phone | POST /phone/shutdown |
| `phone-create` | Create Cloud Phone | POST /phone/profile/add |
| `phone-update` | Update Cloud Phone | POST /phone/profile/update |
| `phone-reset` | Reset Cloud Phone | POST /phone/profile/recover |
| `phone-restart` | Restart Cloud Phone | POST /phone/restart |
| `phone-group-list` | List Phone Groups | POST /phone/group/list |
| `phone-group-create` | Create Cloud Phone Group | POST /phone/group/add |
| `phone-group-update` | Update Cloud Phone Group | POST /phone/group/edit |
| `phone-group-delete` | Delete Cloud Phone Group | POST /phone/group/delete |
| `phone-batch-update-remark` | Batch Update Phone Remark | POST /phone/batchUpdate/remark |
| `phone-batch-update-proxy` | Batch Update Phone Proxy | POST /phone/batchUpdate/proxy |
| `phone-batch-update-group` | Batch Update Phone Group | POST /phone/batchUpdate/group |
| `phone-detail` | Get Cloud Phone Details | POST /phone/detail |
| `phone-adb-info` | Get Cloud Phone ADB Information | POST /phone/adb/get |
| `phone-adb-enable` | Enable Cloud Phone ADB | POST /phone/adb/enable |
| `phone-adb-disable` | Disable Cloud Phone ADB | POST /phone/adb/disable |
| `phone-delete` | Delete Cloud Phones | POST /phone/delete |
| `tag-list` | List Tags | 按资源类型分派，分别对应浏览器、云手机、云电脑标签 |
| `tag-create` | Create Tag | 按资源类型分派，分别对应浏览器、云手机、云电脑标签 |
| `tag-update` | Update Tag | 按资源类型分派，分别对应浏览器、云手机、云电脑标签 |
| `tag-delete` | Delete Tags | 按资源类型分派，分别对应浏览器、云手机、云电脑标签 |
| `tag-update-relations` | Update Tag Associations | 按资源类型分派，分别对应浏览器、云手机、云电脑标签 |
| `utils-proxy-check` | Check Proxy Connection | POST /checkagent |
| `utils-windowbounds` | Set Browser Window Bounds | POST /windowbounds |
| `utils-windowbounds-flexible` | Set Flexible Browser Window Bounds | POST /windowbounds/flexable |

## 桌面主进程对外请求

共 130 个调用位置，可归并为 86 个方法与路径模板组合。下列路径是该版本客户端请求包装器的静态证据。真实鉴权、响应与数据持久化由服务端决定。花括号表示运行时值，缺少前导斜杠的字面量保留原形式。

| 方法 | 路径模板 | 主进程调用位置 |
| --- | --- | --- |
| DELETE | `/v1/browserExtend` | 65938 |
| DELETE | `/v1/browserGroupInfos` | 62580 |
| DELETE | `/v1/browserTags` | 385931 |
| DELETE | `/v1/cloudcomputer/tag` | 386760 |
| DELETE | `/v1/cloudphone/cloudPhoneTags` | 386352 |
| DELETE | `/v1/cloudphone/cloudPhonesEvn` | 381162、446601 |
| DELETE | `/v1/cloudphone/cloudPhonesGroupInfo` | 378146、444179 |
| GET | `/users/currentUser` | 64933 |
| GET | `/v1/browserGroupInfos/{…}` | 62673 |
| GET | `/v1/browserInfos/getApi/{…}` | 61935 |
| GET | `/v1/browserInfos/{…}` | 61855 |
| GET | `/v1/browserTags/getBrowserALLTags` | 385712 |
| GET | `/v1/cloudcomputer/tag/all` | 386537 |
| GET | `/v1/cloudphone/cloudPhoneTags/getCloudPhoneAllTags` | 386088 |
| GET | `/v1/cloudphone/cloudPhonesEvn/checkBinding/{…}` | 365518、365735、433161、433378 |
| GET | `/v1/cloudphone/cloudPhonesEvn/oneClickNewMachineApi/{…}` | 371661、439594 |
| GET | `/v1/cloudphone/cloudPhonesEvn/{…}` | 366034、371078、380007、380160、434985、439384、445843、445958 |
| GET | `/v1/rpaTask/getRpaTaskById` | 71880 |
| GET | `v1/cloudphone/cloudPhonesEvn/getCheckStatusPhone/{…}` | 371374、433512 |
| POST | `/v1/browserExtend/customExtensionList` | 65735 |
| POST | `/v1/browserExtend/getBrowserExtendUser` | 65302 |
| POST | `/v1/browserExtend/getBrowserExtendUserAndBrowserId` | 65492 |
| POST | `/v1/browserExtend/ossDeleteBrowserData` | 71679 |
| POST | `/v1/browserGroupInfos` | 62403 |
| POST | `/v1/browserGroupInfos/list` | 62309 |
| POST | `/v1/browserInfos` | 61573 |
| POST | `/v1/browserInfos/addProfile` | 61657 |
| POST | `/v1/browserInfos/batchUpdateData` | 66012 |
| POST | `/v1/browserInfos/batchUpdatePart` | 67025 |
| POST | `/v1/browserInfos/batchUpdateProxy` | 66112 |
| POST | `/v1/browserInfos/batchUpdateRemark` | 66213 |
| POST | `/v1/browserInfos/deleteFromRecycleBin` | 62023 |
| POST | `/v1/browserInfos/list` | 62128 |
| POST | `/v1/browserInfos/listApi` | 62217 |
| POST | `/v1/browserInfos/openOrClose` | 64776 |
| POST | `/v1/browserInfos/setBrowserFingerPrint` | 71478 |
| POST | `/v1/browserInfos/updateBrowserAccount` | 71584 |
| POST | `/v1/browserInfos/updateCookie` | 63554 |
| POST | `/v1/browserInfos/updateProfile` | 61752 |
| POST | `/v1/browserTags` | 385792 |
| POST | `/v1/browserTags/updateRelations` | 386003 |
| POST | `/v1/cloudcomputer/instance/list` | 384522 |
| POST | `/v1/cloudcomputer/instance/restart` | 384781 |
| POST | `/v1/cloudcomputer/instance/start` | 384608 |
| POST | `/v1/cloudcomputer/instance/stop` | 384695 |
| POST | `/v1/cloudcomputer/tag` | 386609 |
| POST | `/v1/cloudcomputer/tag/updateRelations` | 386838 |
| POST | `/v1/cloudphone/cloudPhoneTags` | 386185 |
| POST | `/v1/cloudphone/cloudPhoneTags/updateRelations` | 386438 |
| POST | `/v1/cloudphone/cloudPhones/setOpenStatus` | 71785 |
| POST | `/v1/cloudphone/cloudPhonesApiOperation/enableRootSwitch` | 375923、442242 |
| POST | `/v1/cloudphone/cloudPhonesApiOperation/getAppList` | 376183、442409 |
| POST | `/v1/cloudphone/cloudPhonesApiOperation/operationApp` | 375072、375379、376463、441623、441872、442642 |
| POST | `/v1/cloudphone/cloudPhonesApiOperation/restartPhone` | 375610、442049 |
| POST | `/v1/cloudphone/cloudPhonesApplicationMarket/installApp` | 374470、441142 |
| POST | `/v1/cloudphone/cloudPhonesApplicationMarket/unInstallApp` | 374767、441377 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateData` | 379818、445691 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateProxy` | 379471、445394 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateRemark` | 378671、444644 |
| POST | `/v1/cloudphone/cloudPhonesEvn/close` | 365644、369900、433287、438228 |
| POST | `/v1/cloudphone/cloudPhonesEvn/setAdb` | 380504、380777、446179、446328 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads` | 372290、434218 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads/batchFiles` | 374016、440575 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads/isFileMd5Exist` | 373739、440257 |
| POST | `/v1/cloudphone/cloudPhonesGroupInfo` | 377362、443463 |
| POST | `/v1/cloudphone/cloudPhonesGroupInfo/list` | 376903、443039 |
| POST | `/v1/globalvaluesetting/getGlobalValue` | 66399 |
| POST | `/v1/globalvaluesetting/getMainValueList` | 66682 |
| POST | `/v1/rpaTask/list` | 67482 |
| POST | `/v1/sysDictionarys/getChildrenListByName` | 60947 |
| POST | `/v1/sysDictionarys/list` | 61144、61374 |
| POST | `/v1/sysUserDeviceInfo` | 72068 |
| POST | `/v1/sysUsers/getFingerSign` | 71397 |
| POST | `/v1/sysUsers/getOSStoken` | 68084 |
| POST | `/v1/sysUsers/getSysProxyList` | 70387 |
| POST | `/v1/sysVersions/getHashV2` | 72144 |
| POST | `v1/cloudphone/cloudPhonesEvn` | 370151、438435 |
| POST | `v1/cloudphone/cloudPhonesEvn/close` | 369626、437997 |
| POST | `v1/cloudphone/cloudPhonesEvn/list` | 369237、437643 |
| PUT | `/v1/browserGroupInfos` | 62492 |
| PUT | `/v1/browserTags` | 385862 |
| PUT | `/v1/cloudcomputer/tag` | 386685 |
| PUT | `/v1/cloudphone/cloudPhoneTags` | 386269 |
| PUT | `/v1/cloudphone/cloudPhonesEvn` | 371166、439314 |
| PUT | `/v1/cloudphone/cloudPhonesGroupInfo` | 377863、443928 |
| PUT | `/v1/rpaTask/modifyStatusById` | 67733 |

## R02 桌面调用链、SSE 与内部系统操作补证

本节基于 `app.asar`（SHA-256 `c411fbe5574f99bf7863b5d5e0aea2b05b7f086ed89fb78c966805c49eca6b47`）内主进程与预加载脚本、包外 `agentHtml` / `bitHelper`、在线前端构建 `202612020413`，并结合 REA 预加载与入口无截断静态分析（`ev_d4126863aac39a694590f6f776b3540d4c61601cf554b33094a14f9320fd5902`，摘要视图 `ev_34c1ae17e824f3a0847c3d36c3675742ff9896fe33156c7345635c95b7e85aac`；见 [rea-evidence.json](rea-evidence.json)）。所有结论均为**静态推导**（0 项运行时观察）。

- **汇总口径**：
  - **单侧 IPC（9 处）**：全部 **9/9 已静态确认**（1 处为主进程内部事件总线，8 处为已被本地 HTTP/SSE/直读 Cookie/自定义更新替代或未接线的预加载遗留通道）。另附核对 2 处边界通道：`exit-when-loading` 已确认（启动加载页），`download-file-progress` 发现主进程写法缺陷（`Q.send` 而非 `Q.webContents.send`），记为**待运行时观察**。
  - **SSE 事件（固定 13 个 + 动态通道）**：13 个主进程字面量事件全部已静态确认；动态中继 `POST /utils/sendCommand` → `vl`/`FS` 中已确认 **4 个**前端发射事件名，另有 **2 个**仅见前端订阅的动态事件（`phone-rpa`、`redirectToAuth`）发送源**仍待核**，且中继接口允许本地客户端透传任意非空事件名。
  - **7 项内部系统 HTTP 操作**：全部 **7/7 主进程实现、状态读写、返回与失败分支已静态确认**；其中 4 项已确认调用方，3 项（`/authinfo`、`/utils/readfile`［已废弃］、`/utils/safeCleanup`）未见前端/工作台/扩展静态调用，外部调用方**仍待核**。

### 一、9 处单侧 IPC 通道与 2 处边界通道

| 通道 | 类别 / 状态 | 页面或触发源 | 主进程处理 / 实际替代链 | 返回、事件与失败分支 | 证据位置 | 依据 |
| --- | --- | --- | --- | --- | --- | --- |
| `rpa-browser-close` | 已确认（主进程内总线） | 浏览器关闭清理处 `e.rpaRun && ipcMain.emit('rpa-browser-close', e.id)` | RPA 任务池 `ipcMain.on('rpa-browser-close')` 定位任务并调 `hanleFinish(e)`；不经过预加载 | 监听器 `try/catch` 记 `y.error` 不上抛 | `electron-main.js @241221`、`@136670` | 静态推导 |
| `save-to-tray-at-launch` | 已确认（遗留未接线） | 预加载暴露 `saveToTrayAtLaunch`，但前端 `B4q904J4.js @27296`、`CG1FUvAH.js @26703` → `Jo3xCB2x.js @222633` 实际走本地 HTTP `POST /configs/save` 写 `to_tray_at_launch` | 主进程无此 IPC handler；由 `Rr()` `@24500` 读库键 `to_tray_at_launch` 供 `_j()` `@509980` 控制最大化 | 若直接调用该 IPC 将因无 handler 报错 | `electron-preload.js @7321`；`Jo3xCB2x.js @222633`；`electron-main.js @24500`、`@509980` | 静态推导 |
| `update-downloaded` | 已确认（遗留已替代） | 前端 `Jo3xCB2x.js [462587,462680)` 仍订阅 `onUpdateDownloaded` 置进度 100% | 主进程 `autoDownload=false`，`update-download` 走自定义 `Ch()` `@322457` 下载 `app.7z` 并校验 SHA-256 后发 `download-progress {percent:100}`（`oj`），不发 `update-downloaded` | 下载或校验失败经 `update-error`（`sj`）回报并删坏包 | `electron-preload.js @8321`；`Jo3xCB2x.js [462587,462680)`；`electron-main.js @322457`、`@508845` | 静态推导 |
| `browser-opening` | 已确认（遗留未接线） | 760 个在线前端无 `onBrowserOpening` 调用 | 主进程无发送点；实际开窗进度走 IPC `opening-status`（`@508165`）与 SSE `browser-opening-msg`（`ul` `@132984`） | 回调不会被触发 | `electron-preload.js @8116`；`electron-main.js @508165`、`@132984` | 静态推导 |
| `get-token` | 已确认（遗留已替代） | 预加载收到后读 `localStorage.BITBROWSER_TOKEN` 并回发 `get-bit-token` | 主进程无发送点；`pj()` `@509660` 先读本地存储 `Hr()`，再直读 `defaultSession.cookies.get({name:'BITBROWSER_TOKEN'})` | 不会触发 | `electron-preload.js [8696,8780)`；`electron-main.js @509660` | 静态推导 |
| `get-bit-token` | 已确认（遗留已替代） | 与 `get-token` 成对，预加载回传令牌 | 主进程无监听点，已被 `pj()` 替代 | 无接收端 | `electron-preload.js [8696,8780)`；`electron-main.js @509660` | 静态推导 |
| `open-phone-browser` | 已确认（遗留未接线） | 760 个在线前端无 `openPhoneBrowser` 调用；实际走本地 HTTP `POST /phone/openphone` | 主进程无 handler | 若调用将因无 handler 报错 | `electron-preload.js @918` | 静态推导 |
| `phone-browser-opneed` | 已确认（遗留含拼写笔误） | 760 个在线前端无 `onPhoneBrowserOpened` 调用；实际改听 SSE `phone-opened` | 主进程无此 IPC 发送点；由 `sl` `@132795` / `NS` `@431614` 发 SSE `phone-opened` | 回调不会被触发 | `electron-preload.js @8961`；`electron-main.js @132795`、`@431614` | 静态推导 |
| `phone-browser-closed` | 已确认（遗留未接线） | 760 个在线前端无 `onPhoneBrowserClosed` 调用；实际改听 SSE `phone-closed` | 主进程无此 IPC 发送点；由 `ol` `@132730` 发 SSE `phone-closed` | 回调不会被触发 | `electron-preload.js @9016`；`electron-main.js @132730` | 静态推导 |
| `exit-when-loading`（附核） | 已确认 | ASAR 启动加载页 `bitLoading*.html` `.exit-btn` 点击绑定 `window.exitWhenLoading` | `ipcMain.on('exit-when-loading')` `@505301` 执行 `app.exit()` | 直接退出进程 | `electron-preload.js @737`；`electron-main.js @505301`；`app.asar @72909339` | 静态推导 |
| `download-file-progress`（附核） | 待核（疑似代码缺陷） | 主进程下载器 `@93693` 调 `$A({rate,url})`；前端 `Jo3xCB2x.js [448898,449306)` 订阅 | `$A(e)` `@507985` 写作 `Q && Q.send('download-file-progress', e)`，但 `Q` 为 `BrowserWindow`（`@500675`）而非 `webContents` | 静态推演 `BrowserWindow` 无 `.send()`，可能抛 `TypeError` 或无法送达，需运行时观察 | `electron-preload.js @8904`；`electron-main.js @93693`、`@500675`、`@507985` | 静态推导 / 待运行时观察 |

### 二、SSE 事件通道与动态事件名（`GET /sse`）

Koa（`electron-main.js [132418,132714)`）与 Fastify（`[431809,432239)`）共用主进程 `EventEmitter` `N`，连接后立刻输出 `retry: 1000\ndata: connected\n\n`，断开时调用 `N.off('data', r)` 回收。本地 HTTP 引擎由 `OA()` `@494002` 按配置在 Koa/Fastify 间切换。

| 事件名 | 来源类型 | 状态 | 发射位置 | 订阅方 / 页面 | 依据 |
| --- | --- | --- | --- | --- | --- |
| `retry` | 固定字面量 | 已确认 | Koa `@132610` / Fastify `@432090` | 所有 `/sse` 连接初始化帧 | 静态推导 |
| `phone-closed` | 固定字面量 | 已确认 | `ol` `@132730`（调 `@150391`） | `environment/iosIndex.vue`、`environment/index.vue`、`synchronizer/index.vue` | 静态推导 |
| `phone-opened` | 固定字面量 | 已确认 | `sl` `@132795`（`@150036`/`@367078`）、`NS` `@431614`（`@435861`） | `environment/iosIndex.vue`、`environment/index.vue` | 静态推导 |
| `browser-closed` | 固定字面量 | 已确认 | `cl` `@132860`（调 `@508634`） | `synchronizer/desktop.vue`（`DQAoamOZ.js`） | 静态推导 |
| `browser-opened` | 固定字面量 | 已确认 | `ll` `@132922`（调 `@508568`） | 外部/本地 SSE 消费 | 静态推导 |
| `browser-opening-msg` | 固定字面量 | 已确认 | `ul` `@132984`（调 `@508239`/`@508471`） | 外部/本地 SSE 消费 | 静态推导 |
| `sync-last-ip` | 固定字面量 | 已确认 | `dl` `@133051`（调 `@509448`，伴随读写 `Gl.LastIpSynced`） | 外部/本地 SSE 消费 | 静态推导 |
| `heartbeat` | 固定字面量 | 已确认 | `fl` `@133111`（调 `@509585`，携带 `{ids}`） | 外部/本地 SSE 消费 | 静态推导 |
| `browser-stop-opening` | 固定字面量 | 已确认 | `pl` `@133168`（调 `@508751`） | 外部/本地 SSE 消费 | 静态推导 |
| `rpa-task-done` | 固定字面量 | 已确认 | `ml` `@133236`（调 `@509909`） | 外部/本地 SSE 消费 | 静态推导 |
| `rpa-task-error` | 固定字面量 | 已确认 | `hl` `@133297`（调 `@135151`） | `../pages/rpa/browser/index.vue`（`PtR6vGap.js`） | 静态推导 |
| `third-login` | 固定字面量 | 已确认 | `gl` `@133359` / `PS` `@431679`（`GET /utils/thirdLogin` `XE`） | `login.vue`、`profile/index.vue`（卸载误写 `thrid-login`）、`resetPassForm.vue` | 静态推导 |
| `synchronizer-state-changed` | 固定 + 动态中继 | 已确认 | 主进程 `_l` `@133418`（`@190993` 等）+ 前端 `DpfqbQcf.js @1617` 经 `/utils/sendCommand` | `synchronizer/index.vue`、`synchronizer/desktop.vue` | 静态推导 |
| `webapp-theme-dark` | 动态中继（`vl`/`FS`） | 已确认 | `Jo3xCB2x.js @219684` → `POST /utils/sendCommand` | `synchronizer/desktop.vue`（`DQAoamOZ.js`） | 静态推导 |
| `webapp-synchronizer-settings` | 动态中继（`vl`/`FS`） | 已确认 | `CZr3v9Pj.js @7629` → `POST /utils/sendCommand` | `synchronizer/index.vue`、`synchronizer/desktop.vue` | 静态推导 |
| `local-port-changed` | 动态中继（`vl`/`FS`） | 已确认 | `../pages/setting/LocalApi.vue`（`DI1zNKWU.js @1803`）→ `POST /utils/sendCommand` | 未见在线前端订阅，面向独立窗口/外部客户端 | 静态推导 |
| `phone-rpa` | 动态中继（疑似） | 待核（缺发射源） | 主进程、在线前端、`agentHtml`、`bitHelper` 均未见发射点 | `../pages/rpa/phone/index.vue`（`CTvruAS_.js @4142`，`e.refresh` 触发刷新） | 静态推导（发送方待核） |
| `redirectToAuth` | 动态中继（疑似） | 待核（缺发射源） | 主进程、在线前端、`agentHtml`、`bitHelper` 均未见发射点 | `MainLayout`（`DyAA5SnQ.js @25647`，`e.url` 触发 `$router.push`） | 静态推导（发送方待核） |
| 任意 `<event>` | 动态中继（`vl`/`FS`） | 开放边界（待核） | `POST /utils/sendCommand`（Koa `@341354` / Fastify `qE` `@464165`）透传请求体任意非空 `event` | 广播至全部 `/sse` 客户端；外部调用方集合静态不可穷举 | 静态推导 |

### 三、7 项内部系统 HTTP 操作调用链

| 接口 | 触发页面 / 调用方 | 鉴权与请求结构（Fastify） | 主进程处理器与状态读写 | 返回与事件 | 失败分支 | 依据 |
| --- | --- | --- | --- | --- | --- | --- |
| `POST /authinfo` | 前端/工作台/扩展未见调用（调用方待核） | 根插件 `oA`（无 `nA`/`iA` 钩子）；`bT` `@456500` 无请求体 | Koa `@337477` / Fastify `kE` `@460836`；只读 `Gr.getServiceLine()` | `z.success({url: "<serviceLine>/v1/apis/ipgeoMethod"})` | 无显式业务失败分支，异常交 `lv` 返回 `z.failError` | 静态推导 |
| `POST /proxy-request` | 包外工作台 `resources/agentHtml/js/index.js @6089`（刷新代理 IP） | 根插件 `oA`；`WT` `@458005` `{url:string}` | Koa `@340152` / Fastify `VE` `@463225`；读 `Xr()` 决定 `httpsAgent`，经 Axios 发 `GET` | HTTP 200 返回 `z.success(data)` | 非 200 返回 `z.fail("status:..., data:...")`；网络错误交全局错误处理 | 静态推导 |
| `POST /utils/readfile` | 前端/工作台/扩展未见调用（日志标 `[deprecated]`，调用方待核） | 根插件 `oA`；`JT` `@458212` `{filepath:string}` | Koa `@340596` / Fastify `UE` `@463571`；只读文件，先经 `Wh` `@331682` 做路径/受限目录 `Bh()`/敏感名 `Vh`/`Hh`/大小 `Nh`/二进制 `Uh` 校验 | `z.success(text)` | 任一路径或文本校验失败抛 `Error` → `z.failError` | 静态推导 |
| `POST /utils/safeCleanup` | 前端/工作台/扩展未见调用（调用方待核） | 根插件 `oA`；`XT` `@458318` 无请求体 | Koa `@340844` / Fastify `WE` `@463793`；1) `await xh()` `@321700` 计算 `app.asar` SHA-256 并调云端 `POST /users/checkFileHash`（`Bo` `@72202`）；2) 异步执行 `Xh()` `@333888`：删旧 `C:\Users\Public\clearRisk.exe`，下载 `https://update.bitbrowser.cn/riskclear/clearRisk.exe` 至 `${userData}\clearRisk.exe` 并启动 | `z.success({level: 0 \| 1})`（`1` 为 `app.asar` 校验未通过） | 非 Windows 或 `xh` 异常回退 `level:0`；`Xh` 异常仅记日志不阻断响应 | 静态推导 |
| `POST /utils/updateLocalServerAuthConfig` | `CgUnAyhy.js @669`（`setting/index.vue`、`McpSection.vue`、`ApiToken.vue`、`LocalApi.vue`） | **路由级 `onRequest: iA`**（`@488726`，仅放行 IPC `get-client-token` 签发的 `Bearer` 令牌）；`QT` `@458365` `{type, token}` | Koa `@340947` / Fastify `GE` `@463876` → `In` `@23941` → 串行写 `${userData}\config.json`（临时文件 + `rename` 原子落盘 `Nn` `@23600`） | `z.success({changed: boolean})` | 鉴权失败 HTTP 403；非法 `type`/空 `token` 返回 `INVALID_AUTH_UPDATE`；读/写失败返回 `INVALID_CONFIG` / `UPDATE_FAILED` | 静态推导 |
| `POST /utils/sendCommand` | `Jo3xCB2x.js @219684`、`LocalApi.vue @1803`、`CZr3v9Pj.js @7629`、`DpfqbQcf.js @1617` 等 | 根插件 `oA`；`nE` `@458510` `{focusMainWindow?:boolean, event?:string, payload?:any}` | Koa `@341255` / Fastify `qE` `@464165`；按需调 `ZA()` `@501394` 聚焦主窗口，调 `vl`/`FS` 向 SSE `N` 广播 | 推送 SSE 帧并返回 `z.success()` | `event` 为空不广播；`ZA()` 异常内部吞错记日志 | 静态推导 |
| `POST /utils/openChildSession` | `../pages/dashboard/index.vue`（`bQj1nW5y.js` 导入 `bY`→`Xa`） | **路由级 `onRequest: iA`**（仅 `Bearer <clientToken>`）；`vE` `@459383` 无请求体 | Koa `@342643` / Fastify `tD` `@465028` → `tg()` `@334987`：Windows 校验并预检 `${resourcesPath}\utils\child-session-launcher.exe --check-launch`（10s 超时）后 `detached` 启动（中文加 `--lang=zh`） | 启动子会话进程并返回 `z.success()` | 鉴权失败 HTTP 403；平台/缺失/退出码 10（已打开）/退出码 11（已在子会话）/预检或启动失败返回对应 `z.failError` | 静态推导 |
