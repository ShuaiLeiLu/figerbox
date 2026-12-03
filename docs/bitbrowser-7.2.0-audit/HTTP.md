# 本地 HTTP 接口逐项对照

以 Windows 7.2.0 安装包里的注册点为准。共 192 个不同的方法与路径。来源列中的“文档”表示新版官方 API 目录中有对应路径引用。已核对 13 页，并参考旧版浏览器和分组文档。其余条目仍有安装包证据。GET/DELETE /mcp 在源码中明确返回 405，OPTIONS 用于预检。这些记录不计作独立产品功能。

参数列列出 Fastify 声明或处理器接触的顶层名称。星号表示 JSON Schema 明确要求。处理器还可能把整个对象传给后端。返回列仅列出能在成功分支直接识别的对象键。完整字段类型、数组项、长度、开放字段、处理器范围和来源请见 [local-http.json](local-http.json)。

FingerBox 列中的行号取自 2026-12-02 的源码快照，对应 [Rust 路由表](../../backend/src/api/mod.rs)。同路径不保证字段、响应、权限、错误及副作用一致；空白匹配也允许桌面已有同类能力。

## 窗口与运行状态（35）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /alldisplays` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @489559 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /bounds/set` | browserId*、bounds* | 业务信封，data 见处理器 | Koa / Fastify @467311 | 无同方法路径 |
| `POST /browser/add` | browserFingerPrint*、proxyMethod*、proxyType*、name、userName、password、remark、groupId、platform、url、isSynOpen、faSecretKey、cookie、host、port、ipCheckService、isIpv6、proxyUserName、proxyPassword、refreshProxyUrl、enableSocks5Udp、country、province、city、workbench、abortImage、abortImageMaxSize、abortMedia、muteAudio、stopWhileNetError、stopWhileIpChange、stopWhileCountryChange、dynamicIpUrl、dynamicIpChannel、isDynamicIpChangeIp、duplicateCheck、isGlobalProxyInfo、syncTabs、syncCookies、syncIndexedDb、syncLocalStorage、syncBookmarks、syncAuthorization、credentialsEnableService、syncHistory、syncExtensions、isValidUsername、allowedSignin、clearCacheFilesBeforeLaunch、clearCacheWithoutExtensions、clearCookiesBeforeLaunch、clearHistoriesBeforeLaunch、randomFingerprint、disableGpu、disableTranslatePopup、disableNotifications、disableClipboard、memorySaver | 业务信封，data 见处理器 | Koa / Fastify @471136 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L86 |
| `POST /browser/cacheIp` | id、ipData、countryName、ip | 业务信封，data 见处理器 | Koa / Fastify @489761 | 无同方法路径 |
| `POST /browser/close` | id* | 业务信封，data 见处理器 | Koa / Fastify @470945 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L129 |
| `POST /browser/close/all` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @471038 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L130 |
| `POST /browser/close/byseqs` | seqs* | 业务信封，data 见处理器 | Koa / Fastify @470988 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/closing/reset` | id* | 业务信封，data 见处理器 | Koa / Fastify @471085 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/cookies/clear` | browserId*、saveSynced | 业务信封，data 见处理器 | Koa / Fastify @472529 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L147 |
| `POST /browser/cookies/format` | cookie、hostname | 业务信封，data 见处理器 | Koa / Fastify @472477 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/cookies/get` | browserId* | 业务信封，data 见处理器 | Koa / Fastify @472379 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L145 |
| `POST /browser/cookies/set` | browserId*、cookies*、length | 业务信封，data 见处理器 | Koa / Fastify @472428 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L146 |
| `POST /browser/delete` | id* | 业务信封，data 见处理器 | Koa / Fastify @471317 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L88 |
| `POST /browser/delete/ids` | ids*、length、some | 业务信封，data 见处理器 | Koa / Fastify @471361 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L89 |
| `POST /browser/detail` | id* | 业务信封，data 见处理器 | Koa / Fastify @471409 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L85 |
| `POST /browser/fingerprint/random` | browserId* | 业务信封，data 见处理器 | Koa / Fastify @472323 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L141 |
| `POST /browser/group/update` | groupId*、browserIds* | 业务信封，data 见处理器 | Koa / Fastify @471729 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L142 |
| `POST /browser/list` | page*、pageSize*、groupId、name、remark、seq、minSeq、maxSeq、ownedByMe、opened、sort | 业务信封，data 见处理器 | Koa / Fastify @471453 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L84 |
| `POST /browser/list/concise` | page*、pageSize* | 业务信封，data 见处理器 | Koa / Fastify @471495 | 无同方法路径 |
| `POST /browser/modify` | id*、browserFingerPrint、name、userName、password、remark、proxyMethod、proxyType、groupId、platform、url、isSynOpen、faSecretKey、cookie、host、port、ipCheckService、isIpv6、proxyUserName、proxyPassword、refreshProxyUrl、enableSocks5Udp、country、province、city、workbench、abortImage、abortImageMaxSize、abortMedia、muteAudio、stopWhileNetError、stopWhileIpChange、stopWhileCountryChange、dynamicIpUrl、dynamicIpChannel、isDynamicIpChangeIp、duplicateCheck、isGlobalProxyInfo、syncTabs、syncCookies、syncIndexedDb、syncLocalStorage、syncBookmarks、syncAuthorization、credentialsEnableService、syncHistory、syncExtensions、isValidUsername、allowedSignin、clearCacheFilesBeforeLaunch、clearCacheWithoutExtensions、clearCookiesBeforeLaunch、clearHistoriesBeforeLaunch、randomFingerprint、disableGpu、disableTranslatePopup、disableNotifications、disableClipboard、memorySaver | 业务信封，data 见处理器 | Koa / Fastify @471177 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/open` | id*、args、queue、ignoreDefaultUrls、newPageUrl | coreVersion、driver、groupId、http、name、pid、protocol、remark、seq、ws | Koa / Fastify @470871 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L126 |
| `POST /browser/opened/ids` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @471545 | 同方法路径 L132 |
| `POST /browser/opened/list` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @472274 | 同方法路径 L133 |
| `POST /browser/pids` | ids* | 业务信封，data 见处理器 | Koa / Fastify @471593 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/pids/alive` | ids | 业务信封，data 见处理器 | Koa / Fastify @471635 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/pids/all` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @471683 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/ports` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @472231 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser/proxy/update` | ids*、proxyMethod*、proxyType* | 业务信封，data 见处理器 | Koa / Fastify @471830 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L143 |
| `POST /browser/proxyCheck` | id | needCheck、url | Koa / Fastify @489713 | 无同方法路径 |
| `POST /browser/remark/update` | browserIds*、remark | 业务信封，data 见处理器 | Koa / Fastify @471779 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L144 |
| `POST /browser/reopenAtPos` | ids、all | 业务信封，data 见处理器 | Koa / Fastify @472182 | 无同方法路径 |
| `POST /browser/update` | browserFingerPrint*、proxyMethod*、proxyType*、id、name、userName、password、remark、groupId、platform、url、isSynOpen、faSecretKey、cookie、host、port、ipCheckService、isIpv6、proxyUserName、proxyPassword、refreshProxyUrl、enableSocks5Udp、country、province、city、workbench、abortImage、abortImageMaxSize、abortMedia、muteAudio、stopWhileNetError、stopWhileIpChange、stopWhileCountryChange、dynamicIpUrl、dynamicIpChannel、isDynamicIpChangeIp、duplicateCheck、isGlobalProxyInfo、syncTabs、syncCookies、syncIndexedDb、syncLocalStorage、syncBookmarks、syncAuthorization、credentialsEnableService、syncHistory、syncExtensions、isValidUsername、allowedSignin、clearCacheFilesBeforeLaunch、clearCacheWithoutExtensions、clearCookiesBeforeLaunch、clearHistoriesBeforeLaunch、randomFingerprint、disableGpu、disableTranslatePopup、disableNotifications、disableClipboard、memorySaver | 业务信封，data 见处理器 | Koa / Fastify @471221 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L87 |
| `POST /browser/update/partial` | ids*、cookie、name、browserFingerPrint、remark、groupId、proxyMethod、proxyType、host、port、proxyUserName、proxyPassword | 业务信封，data 见处理器 | Koa / Fastify @471265 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /windowbounds` | type、width、height、startX、startY、col、spaceX、spaceY、offsetX、offsetY、ids、seqlist、t | 业务信封，data 见处理器 | Koa / Fastify @489466 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 仅非生产 L211 |
| `POST /windowbounds/flexable` | seqlist、screenId、orderBy | 业务信封，data 见处理器 | Koa / Fastify @489508 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 仅非生产 L212 |

## 分组、标签与缓存（24）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /browserTag/create` | tagName*、tagColor* | 业务信封，data 见处理器 | Koa / Fastify @472721 [文档](https://doc2.bitbrowser.cn/browserTags.html) | 无同方法路径 |
| `POST /browserTag/delete` | ids* | 业务信封，data 见处理器 | Koa / Fastify @472815 [文档](https://doc2.bitbrowser.cn/browserTags.html) | 无同方法路径 |
| `POST /browserTag/list` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @472676 [文档](https://doc2.bitbrowser.cn/browserTags.html) | 无同方法路径 |
| `POST /browserTag/update` | id*、tagName*、tagColor* | 业务信封，data 见处理器 | Koa / Fastify @472768 [文档](https://doc2.bitbrowser.cn/browserTags.html) | 无同方法路径 |
| `POST /browserTag/updateRelation` | browserId*、addTagIds*、removeTagIds* | 业务信封，data 见处理器 | Koa / Fastify @472862 [文档](https://doc2.bitbrowser.cn/browserTags.html) | 无同方法路径 |
| `POST /cache/clear` | ids* | 业务信封，data 见处理器 | Koa / Fastify @472083 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L148 |
| `POST /cache/clear/exceptExtensions` | ids* | 业务信封，data 见处理器 | Koa / Fastify @472124 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L149 |
| `POST /cache/delete` | cacheName*、cacheKey* | 业务信封，data 见处理器 | Koa / Fastify @490546 | 无同方法路径 |
| `POST /cacheData/getData` | dataKey、serverType | 业务信封，data 见处理器 | Koa / Fastify @467625 | 无同方法路径 |
| `POST /cloudPcTag/create` | tagName*、tagColor* | 业务信封，data 见处理器 | Koa / Fastify @473218 | 无同方法路径 |
| `POST /cloudPcTag/delete` | ids* | 业务信封，data 见处理器 | Koa / Fastify @473312 | 无同方法路径 |
| `POST /cloudPcTag/list` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @473173 | 无同方法路径 |
| `POST /cloudPcTag/update` | id*、tagName*、tagColor* | 业务信封，data 见处理器 | Koa / Fastify @473265 | 无同方法路径 |
| `POST /cloudPcTag/updateRelation` | pcId*、addTagIds*、removeTagIds* | 业务信封，data 见处理器 | Koa / Fastify @473359 | 无同方法路径 |
| `POST /cloudPhoneTag/create` | tagName*、tagColor* | 业务信封，data 见处理器 | Koa / Fastify @472965 [文档](https://doc2.bitbrowser.cn/cloudPhoneTags.html) | 无同方法路径 |
| `POST /cloudPhoneTag/delete` | ids* | 业务信封，data 见处理器 | Koa / Fastify @473065 [文档](https://doc2.bitbrowser.cn/cloudPhoneTags.html) | 无同方法路径 |
| `POST /cloudPhoneTag/list` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @472917 [文档](https://doc2.bitbrowser.cn/cloudPhoneTags.html) | 无同方法路径 |
| `POST /cloudPhoneTag/update` | id*、tagName*、tagColor* | 业务信封，data 见处理器 | Koa / Fastify @473015 [文档](https://doc2.bitbrowser.cn/cloudPhoneTags.html) | 无同方法路径 |
| `POST /cloudPhoneTag/updateRelation` | cloudPhoneId*、addTagIds*、removeTagIds* | 业务信封，data 见处理器 | Koa / Fastify @473115 [文档](https://doc2.bitbrowser.cn/cloudPhoneTags.html) | 无同方法路径 |
| `POST /group/add` | groupName*、sortNum* | 业务信封，data 见处理器 | Koa / Fastify @471880 [文档](https://doc2.bitbrowser.cn/jiekou/fen-zu-jie-kou.html) | 同方法路径 L152 |
| `POST /group/delete` | id* | 业务信封，data 见处理器 | Koa / Fastify @471959 [文档](https://doc2.bitbrowser.cn/jiekou/fen-zu-jie-kou.html) | 同方法路径 L154 |
| `POST /group/detail` | id* | 业务信封，data 见处理器 | Koa / Fastify @472001 [文档](https://doc2.bitbrowser.cn/jiekou/fen-zu-jie-kou.html) | 同方法路径 L155 |
| `POST /group/edit` | id*、groupName*、sortNum* | 业务信封，data 见处理器 | Koa / Fastify @471919 [文档](https://doc2.bitbrowser.cn/jiekou/fen-zu-jie-kou.html) | 同方法路径 L153 |
| `POST /group/list` | page*、pageSize*、all、searchParas | 业务信封，data 见处理器 | Koa / Fastify @472043 [文档](https://doc2.bitbrowser.cn/jiekou/fen-zu-jie-kou.html) | 同方法路径 L151 |

## 标签页、截图、书签与 Cookie（13）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /bookmarks/get` | browserId | 业务信封，data 见处理器 | Koa / Fastify @489850 | 无同方法路径 |
| `POST /bookmarks/save` | browserId、bookmarks | 业务信封，data 见处理器 | Koa / Fastify @489806 | 无同方法路径 |
| `POST /cookies/update` | browserId | 业务信封，data 见处理器 | Koa / Fastify @489669 | 无同方法路径 |
| `POST /screenshot` | browserId*、path* | 业务信封，data 见处理器 | Koa / Fastify @480867 | 无同方法路径 |
| `POST /tabs/close` | browserId*、urls* | 业务信封，data 见处理器 | Koa / Fastify @480604 | 无同方法路径 |
| `POST /tabs/close/active` | ids、keepSafe | 业务信封，data 见处理器 | Koa / Fastify @480691 | 无同方法路径 |
| `POST /tabs/close/except` | browserId*、url* | 业务信封，data 见处理器 | Koa / Fastify @480644 | 无同方法路径 |
| `POST /tabs/deduplication` | browserId* | 业务信封，data 见处理器 | Koa / Fastify @480738 | 无同方法路径 |
| `POST /tabs/list` | browserId* | 业务信封，data 见处理器 | Koa / Fastify @480480 | 无同方法路径 |
| `POST /tabs/openurl` | browserId*、url*、active* | 业务信封，data 见处理器 | Koa / Fastify @480519 | 无同方法路径 |
| `POST /tabs/openurls` | browserId*、urls*、closeOthers | 业务信封，data 见处理器 | Koa / Fastify @480561 | 无同方法路径 |
| `POST /tabs/refresh` | browserId*、url*、ignoreCache | 业务信封，data 见处理器 | Koa / Fastify @480786 | 无同方法路径 |
| `POST /tabs/save` | browserId、tabs | 业务信封，data 见处理器 | Koa / Fastify @480828 | 无同方法路径 |

## 同步器（27）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /synchronizer/input/clear` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486603 | 无同方法路径 |
| `POST /synchronizer/input/focused` | text、values | 业务信封，data 见处理器 | Koa / Fastify @486547 | 无同方法路径 |
| `POST /synchronizer/input/paste` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486657 | 无同方法路径 |
| `POST /synchronizer/opened-by-version` | versions | 业务信封，data 见处理器 | Koa / Fastify @485495 | 无同方法路径 |
| `POST /synchronizer/pause` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485700 | 无同方法路径 |
| `POST /synchronizer/pause-status` | 开放对象或委托处理 | paused | Koa / Fastify @485797 | 无同方法路径 |
| `POST /synchronizer/restart` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485650 | 无同方法路径 |
| `POST /synchronizer/resume` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485748 | 无同方法路径 |
| `POST /synchronizer/session/last-start` | masterBrowserId | 业务信封，data 见处理器 | Koa / Fastify @486711 | 无同方法路径 |
| `POST /synchronizer/settings/get` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486772 | 无同方法路径 |
| `POST /synchronizer/shortcut/get` | 开放对象或委托处理 | shortcut | Koa / Fastify @486888 | 无同方法路径 |
| `POST /synchronizer/shortcut/set` | shortcut | message、success | Koa / Fastify @486943 | 无同方法路径 |
| `POST /synchronizer/shortcuts/register` | 开放对象或委托处理 | conflicts、failed、registered、success | Koa / Fastify @486827 | 无同方法路径 |
| `POST /synchronizer/start` | browserIds、masterBrowserId | 业务信封，data 见处理器 | Koa / Fastify @485555 | 无同方法路径 |
| `POST /synchronizer/stop` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485603 | 无同方法路径 |
| `POST /synchronizer/sync-browsers` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485852 | 无同方法路径 |
| `POST /synchronizer/tabs/close/active` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486264 | 无同方法路径 |
| `POST /synchronizer/tabs/close/blank` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486384 | 无同方法路径 |
| `POST /synchronizer/tabs/close/others` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486324 | 无同方法路径 |
| `POST /synchronizer/tabs/open` | links、openFirstLinkInCurrentTab | 业务信封，data 见处理器 | Koa / Fastify @486443 | 无同方法路径 |
| `POST /synchronizer/tabs/sync` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486495 | 无同方法路径 |
| `POST /synchronizer/window/active` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485908 | 无同方法路径 |
| `POST /synchronizer/window/arrange-controlled` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486134 | 无同方法路径 |
| `POST /synchronizer/window/minimize` | browserIds | 业务信封，data 见处理器 | Koa / Fastify @486076 | 无同方法路径 |
| `POST /synchronizer/window/uniform-size` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486202 | 无同方法路径 |
| `POST /synchronizer/window/view` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @486022 | 无同方法路径 |
| `POST /synchronizer/window/view-all` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @485964 | 无同方法路径 |

## 任务自动化（2）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /rpa/run` | id* | 业务信封，data 见处理器 | Koa / Fastify @472580 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /rpa/stop` | id* | 业务信封，data 见处理器 | Koa / Fastify @472617 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |

## 云手机（46）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /phone/adb/disable` | ids* | 业务信封，data 见处理器 | Koa / Fastify @477300 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/adb/enable` | ids* | 业务信封，data 见处理器 | Koa / Fastify @477254 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/adb/get` | id* | 业务信封，data 见处理器 | Koa / Fastify @477211 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/batchUpdate/group` | phoneIds*、groupId*、length | 业务信封，data 见处理器 | Koa / Fastify @477116 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/batchUpdate/proxy` | phoneIds*、host*、port*、proxyUserName*、proxyPassword*、udp、ipCheckService | 业务信封，data 见处理器 | Koa / Fastify @477063 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/batchUpdate/remark` | phoneIds*、remark*、remarkType*、length | 业务信封，data 见处理器 | Koa / Fastify @477009 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/bounds` | ids、seqlist、width、height、startX、startY、col、spaceX、spaceY、offsetX、offsetY、hasOwnProperty | 业务信封，data 见处理器 | Koa / Fastify @475809 | 无同方法路径 |
| `POST /phone/clearAppData` | id*、packageName* | 业务信封，data 见处理器 | Koa / Fastify @476776 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/clearUploadCache` | path | 业务信封，data 见处理器 | Koa / Fastify @476396 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/close` | ids | 业务信封，data 见处理器 | Koa / Fastify @475382 | 无同方法路径 |
| `POST /phone/close/all` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @475569 | 无同方法路径 |
| `POST /phone/closeApp` | id*、packageName* | 业务信封，data 见处理器 | Koa / Fastify @476587 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/closeKeepState` | configs | 业务信封，data 见处理器 | Koa / Fastify @475519 | 无同方法路径 |
| `POST /phone/delete` | ids* | 业务信封，data 见处理器 | Koa / Fastify @477347 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/detail` | id* | 业务信封，data 见处理器 | Koa / Fastify @477169 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/getInstalledAppList` | id* | 业务信封，data 见处理器 | Koa / Fastify @476721 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/group/add` | groupName*、sortNum* | 业务信封，data 见处理器 | Koa / Fastify @476870 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/group/delete` | id* | 业务信封，data 见处理器 | Koa / Fastify @476961 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/group/edit` | id*、groupName*、sortNum* | 业务信封，data 见处理器 | Koa / Fastify @476915 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/group/list` | page、pageSize、all、searchParas | 业务信封，data 见处理器 | Koa / Fastify @476824 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/installApp` | id*、appId* | 业务信封，data 见处理器 | Koa / Fastify @476448 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/isAlwaysOnTop` | id | 业务信封，data 见处理器 | Koa / Fastify @475664 | 无同方法路径 |
| `POST /phone/launchApp` | id*、packageName* | 业务信封，data 见处理器 | Koa / Fastify @476542 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/list` | page、pageSize、groupId、name、remark、seq、minSeq、maxSeq、host、envType、sort | 业务信封，data 见处理器 | Koa / Fastify @476032 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/minimize` | id | 业务信封，data 见处理器 | Koa / Fastify @475851 | 无同方法路径 |
| `POST /phone/open` | id、width、height、x、y、useProxy | 业务信封，data 见处理器 | Koa / Fastify @475252 | 无同方法路径 |
| `POST /phone/opened/configs` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @475759 | 无同方法路径 |
| `POST /phone/opened/ids` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @475713 | 无同方法路径 |
| `POST /phone/openphone` | id* | 业务信封，data 见处理器 | Koa / Fastify @475292 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/profile/add` | regionId*、computeType*、host*、port*、proxyUserName*、proxyPassword*、name、remark、udp、cloudPhonesFingerPrint | 业务信封，data 见处理器 | Koa / Fastify @476159 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/profile/recover` | id* | 业务信封，data 见处理器 | Koa / Fastify @476299 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/profile/update` | id*、regionId、computeType、host、port、proxyUserName、proxyPassword、name、remark、udp、cloudPhonesFingerPrint | 业务信封，data 见处理器 | Koa / Fastify @476206 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/qunkong/close` | ids | 业务信封，data 见处理器 | Koa / Fastify @475470 | 无同方法路径 |
| `POST /phone/qunkong/ids` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @475423 | 无同方法路径 |
| `POST /phone/reconnect` | 开放对象或委托处理 | 业务信封，data 见处理器 | Koa / Fastify @475337 | 无同方法路径 |
| `POST /phone/reloadurl` | id、url | 业务信封，data 见处理器 | Koa / Fastify @475987 | 无同方法路径 |
| `POST /phone/resize` | id、width、height、x、y | 业务信封，data 见处理器 | Koa / Fastify @475895 | 无同方法路径 |
| `POST /phone/restart` | id* | 业务信封，data 见处理器 | Koa / Fastify @476631 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/root/switch` | id*、enable* | 业务信封，data 见处理器 | Koa / Fastify @476674 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/running` | id* | 业务信封，data 见处理器 | Koa / Fastify @476256 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/setAlwaysOnTop` | id、onTop | 业务信封，data 见处理器 | Koa / Fastify @475614 | 无同方法路径 |
| `POST /phone/shutdown` | id* | 业务信封，data 见处理器 | Koa / Fastify @476115 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/suspend` | id* | 业务信封，data 见处理器 | Koa / Fastify @476072 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/togglemaximize` | id | 业务信封，data 见处理器 | Koa / Fastify @475937 | 无同方法路径 |
| `POST /phone/unInstallApp` | id*、packageName* | 业务信封，data 见处理器 | Koa / Fastify @476494 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |
| `POST /phone/uploadFile` | ids、path、length、t | 业务信封，data 见处理器 | Koa / Fastify @476350 [文档](https://doc2.bitbrowser.cn/jiekou/cloud-phone.html) | 无同方法路径 |

## 云电脑（4）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /cloudpc/instance/list` | page*、pageSize* | 业务信封，data 见处理器 | Koa / Fastify @468662 [文档](https://doc2.bitbrowser.cn/yundiannaojiekou.html) | 无同方法路径 |
| `POST /cloudpc/instance/restart` | id* | 业务信封，data 见处理器 | Koa / Fastify @468816 [文档](https://doc2.bitbrowser.cn/yundiannaojiekou.html) | 无同方法路径 |
| `POST /cloudpc/instance/start` | id* | 业务信封，data 见处理器 | Koa / Fastify @468713 [文档](https://doc2.bitbrowser.cn/yundiannaojiekou.html) | 无同方法路径 |
| `POST /cloudpc/instance/stop` | id* | 业务信封，data 见处理器 | Koa / Fastify @468765 [文档](https://doc2.bitbrowser.cn/yundiannaojiekou.html) | 无同方法路径 |

## 传输协议（6）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /health` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @489076 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L58 |
| `DELETE /mcp` | headers | 405 | Fastify @466939 | 无同方法路径 |
| `GET /mcp` | headers | 405 | Fastify @466922 | 无同方法路径 |
| `OPTIONS /mcp` | 未声明请求体 | 204 预检 | Fastify @466853 | 无同方法路径 |
| `POST /mcp` | body、headers、log、raw | Streamable HTTP 请求 | Fastify @466904 | 无同方法路径 |
| `GET /sse` | 未声明请求体 | 服务端事件流 | Koa / Fastify @431809 | 同方法路径 L81 |

## 配置、日志与其他桌面服务（35）

| 方法及路径 | 请求字段 | 成功结果或行为 | 源码及公开文档 | FingerBox |
| --- | --- | --- | --- | --- |
| `POST /ads` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @489600 | 无同方法路径 |
| `POST /authinfo` | 未声明请求体（`bT`） | 返回当前线路 `/v1/apis/ipgeoMethod` 地址，详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @489389 | 无同方法路径 |
| `POST /autopaste` | browserId、url、text | 业务信封，data 见处理器 | Koa / Fastify @489427 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /browser-info` | id | 业务信封，data 见处理器 | Koa / Fastify @489150 | 无同方法路径 |
| `POST /checkagent` | host、port、proxyType、proxyUserName、proxyPassword | 业务信封，data 见处理器 | Koa / Fastify @489229 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 同方法路径 L196 |
| `POST /configs/all` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @469814 | 同方法路径 L198 |
| `POST /configs/autopaste/shortcutKey` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @469941 | 无同方法路径 |
| `POST /configs/delete` | name | 业务信封，data 见处理器 | Koa / Fastify @469897 | 无同方法路径 |
| `POST /configs/save` | process_protect_period、synchronizer_settings | 业务信封，data 见处理器 | Koa / Fastify @469855 | 同方法路径 L199 |
| `POST /extralog/add` | log_key*、log_value* | 业务信封，data 见处理器 | Koa / Fastify @474804 [文档](https://doc2.bitbrowser.cn/jiekou/local-db-api.html) | 无同方法路径 |
| `POST /extralog/clear` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @475024 [文档](https://doc2.bitbrowser.cn/jiekou/local-db-api.html) | 无同方法路径 |
| `POST /extralog/delete` | ids* | 业务信封，data 见处理器 | Koa / Fastify @474846 [文档](https://doc2.bitbrowser.cn/jiekou/local-db-api.html) | 无同方法路径 |
| `POST /extralog/detail` | id | 业务信封，data 见处理器 | Koa / Fastify @474936 [文档](https://doc2.bitbrowser.cn/jiekou/local-db-api.html) | 无同方法路径 |
| `POST /extralog/list` | page、page_size、search_key、search_value、order_by、from、to | 业务信封，data 见处理器 | Koa / Fastify @474981 [文档](https://doc2.bitbrowser.cn/jiekou/local-db-api.html) | 无同方法路径 |
| `POST /extralog/update` | id、log_key、log_value | 业务信封，data 见处理器 | Koa / Fastify @474891 [文档](https://doc2.bitbrowser.cn/jiekou/local-db-api.html) | 无同方法路径 |
| `POST /ip-data` | id | 业务信封，data 见处理器 | Koa / Fastify @489192 | 无同方法路径 |
| `POST /locale` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @489633 | 无同方法路径 |
| `POST /logs/upload` | 未声明请求体 | message、ossPath | Koa / Fastify @490393 | 无同方法路径 |
| `POST /proxy-again` | browserId | 业务信封，data 见处理器 | Koa / Fastify @489348 | 无同方法路径 |
| `POST /proxy-request` | url（`WT`） | 代发 `GET` 代理请求（`agentHtml` 调用），详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @489893 | 无同方法路径 |
| `POST /refreship` | id | 业务信封，data 见处理器 | Koa / Fastify @489269 | 无同方法路径 |
| `POST /reportSysInfos` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @490148 | 无同方法路径 |
| `POST /synclastip` | browserId、ip、country | 业务信封，data 见处理器 | Koa / Fastify @489308 | 无同方法路径 |
| `POST /userInfo` | 未声明请求体 | controlCount、controlEndTime、menuCodes、userName | Koa / Fastify @489112 | 无同方法路径 |
| `POST /utils/blockedCNDomains` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @490239 | 无同方法路径 |
| `POST /utils/blockedSubAccountDomains` | 未声明请求体 | blockedSubAccountDomains、whiteSubAccountDomains | Koa / Fastify @490291 | 无同方法路径 |
| `POST /utils/openChildSession` | 未声明请求体（`vE`，`onRequest: iA` 限 `Bearer clientToken`） | Windows 预检并启动 `child-session-launcher.exe`，详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @490588 | 无同方法路径 |
| `POST /utils/readexcel` | filepath | 业务信封，data 见处理器 | Koa / Fastify @489936 [文档](https://doc2.bitbrowser.cn/jiekou/liu-lan-qi-jie-kou.html) | 无同方法路径 |
| `POST /utils/readfile` | filepath（`JT`，已标 `[deprecated]`） | 经 `Wh` 安全校验读取本地文本文件，详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @489981 | 无同方法路径 |
| `POST /utils/registerWindowBoundsShortcuts` | 未声明请求体 | 业务信封，data 见处理器 | Koa / Fastify @490481 | 无同方法路径 |
| `POST /utils/safeCleanup` | 未声明请求体（`XT`） | 云端校验 `app.asar` SHA-256 并返回 `{level}`，同时异步下载执行 `clearRisk.exe`，详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @490025 | 无同方法路径 |
| `POST /utils/sendCommand` | focusMainWindow、event、payload（`nE`） | 可选聚焦主窗口并向 `/sse` 广播动态事件，详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @490192 | 无同方法路径 |
| `POST /utils/setShortcut` | iconName、command、name、description | 业务信封，data 见处理器 | Koa / Fastify @490434 | 无同方法路径 |
| `GET /utils/thirdLogin` | query、redirect | 业务信封，data 见处理器 | Koa / Fastify @490351 | 无同方法路径 |
| `POST /utils/updateLocalServerAuthConfig` | type、token（`QT`，`onRequest: iA` 限 `Bearer clientToken`） | 原子写入 `${userData}\config.json` 并返回 `{changed}`，详见 [R02](DESKTOP-INTERFACES.md#三7-项内部系统-http-操作调用链) | Koa / Fastify @490072 | 无同方法路径 |

## FingerBox 的 32 组同签名接口

下表将比特 Schema 顶层键与本项目 Rust 反序列化结构直接比较。表中候选项需要结合处理器确认，嵌套对象、Serde 自定义行为和任意 JSON 字典不适合仅靠字段名判定。

| 接口 | FingerBox 请求结构 / 定义行 | 比特 Schema 中出现、我方结构未列出的顶层键 |
| --- | --- | --- |
| `GET /sse` | 无显式 JSON 请求体 · backend/src/api/mod.rs L231 | 未做结构字段比较 |
| `POST /health` | 无显式 JSON 请求体 · backend/src/api/mod.rs L223 | 未做结构字段比较 |
| `POST /checkagent` | CheckAgentReq · backend/src/api/mod.rs L1466 | 未发现仅比特声明的顶层键 |
| `POST /windowbounds` | WindowBoundsRequest · backend/src/api/mod.rs L1482 | type |
| `POST /windowbounds/flexable` | FlexableBoundsReq · backend/src/api/mod.rs L1502 | screenId |
| `POST /browser/open` | OpenReq · backend/src/api/mod.rs L513 | queue、ignoreDefaultUrls、newPageUrl |
| `POST /browser/close` | IdReq · backend/src/api/mod.rs L547 | 未发现仅比特声明的顶层键 |
| `POST /browser/close/all` | 无显式 JSON 请求体 · backend/src/api/mod.rs L557 | 未做结构字段比较 |
| `POST /browser/add` | BrowserProfile · backend/src/api/mod.rs L380 | userName、isSynOpen、ipCheckService、isIpv6、refreshProxyUrl、country、province、city、workbench、abortImage、abortImageMaxSize、abortMedia、muteAudio、dynamicIpUrl、dynamicIpChannel、isDynamicIpChangeIp、duplicateCheck、isGlobalProxyInfo、syncTabs、syncCookies、syncIndexedDb、syncLocalStorage、syncBookmarks、syncAuthorization、credentialsEnableService、syncHistory、syncExtensions、isValidUsername、allowedSignin、clearCacheWithoutExtensions、clearCookiesBeforeLaunch、clearHistoriesBeforeLaunch、randomFingerprint、disableGpu、disableTranslatePopup、disableNotifications、disableClipboard、memorySaver |
| `POST /browser/update` | BrowserProfile · backend/src/api/mod.rs L380 | userName、isSynOpen、ipCheckService、isIpv6、refreshProxyUrl、country、province、city、workbench、abortImage、abortImageMaxSize、abortMedia、muteAudio、dynamicIpUrl、dynamicIpChannel、isDynamicIpChangeIp、duplicateCheck、isGlobalProxyInfo、syncTabs、syncCookies、syncIndexedDb、syncLocalStorage、syncBookmarks、syncAuthorization、credentialsEnableService、syncHistory、syncExtensions、isValidUsername、allowedSignin、clearCacheWithoutExtensions、clearCookiesBeforeLaunch、clearHistoriesBeforeLaunch、randomFingerprint、disableGpu、disableTranslatePopup、disableNotifications、disableClipboard、memorySaver |
| `POST /browser/delete` | IdReq · backend/src/api/mod.rs L434 | 未发现仅比特声明的顶层键 |
| `POST /browser/delete/ids` | IdsReq · backend/src/api/mod.rs L456 | 未发现仅比特声明的顶层键 |
| `POST /browser/detail` | IdReq · backend/src/api/mod.rs L360 | 未发现仅比特声明的顶层键 |
| `POST /browser/list` | BrowserListReq · backend/src/api/mod.rs L296 | remark、seq、minSeq、maxSeq、ownedByMe |
| `POST /browser/opened/ids` | 无显式 JSON 请求体 · backend/src/api/mod.rs L579 | 未做结构字段比较 |
| `POST /browser/group/update` | BatchGroupReq · backend/src/api/mod.rs L888 | browserIds |
| `POST /browser/remark/update` | BatchRemarkReq · backend/src/api/mod.rs L956 | browserIds |
| `POST /browser/proxy/update` | BatchProxyReq · backend/src/api/mod.rs L926 | 未发现仅比特声明的顶层键 |
| `POST /group/add` | GroupAddReq · backend/src/api/mod.rs L1088 | 未发现仅比特声明的顶层键 |
| `POST /group/edit` | GroupEditReq · backend/src/api/mod.rs L1130 | 未发现仅比特声明的顶层键 |
| `POST /group/delete` | IdReq · backend/src/api/mod.rs L1161 | 未发现仅比特声明的顶层键 |
| `POST /group/detail` | IdReq · backend/src/api/mod.rs L1175 | 未发现仅比特声明的顶层键 |
| `POST /group/list` | GroupListReq · backend/src/api/mod.rs L1056 | all |
| `POST /cache/clear` | IdsReq · backend/src/api/mod.rs L1022 | 未发现仅比特声明的顶层键 |
| `POST /cache/clear/exceptExtensions` | IdsReq · backend/src/api/mod.rs L1032 | 未发现仅比特声明的顶层键 |
| `POST /browser/opened/list` | 无显式 JSON 请求体 · backend/src/api/mod.rs L589 | 未做结构字段比较 |
| `POST /browser/fingerprint/random` | RandomFpReq · backend/src/api/mod.rs L866 | 未发现仅比特声明的顶层键 |
| `POST /browser/cookies/get` | CookiesGetReq · backend/src/api/mod.rs L976 | 未发现仅比特声明的顶层键 |
| `POST /browser/cookies/set` | CookiesSetReq · backend/src/api/mod.rs L996 | 未发现仅比特声明的顶层键 |
| `POST /browser/cookies/clear` | CookiesGetReq · backend/src/api/mod.rs L1009 | saveSynced |
| `POST /configs/all` | 无显式 JSON 请求体 · backend/src/api/mod.rs L1549 | 未做结构字段比较 |
| `POST /configs/save` | HashMap<String, Value> · backend/src/api/mod.rs L1565 | 未做结构字段比较 |
