# 在线前端构建 202612020413

该构建来自桌面主窗口配置指向的公开客户端入口。它可独立升级，与固定版本安装包分别编号。读取仅覆盖静态网页和 JS，无登录态。完整清单附每个脚本的 SHA-256、导入关系和调用位置。[在线客户端](https://client.bitbrowser.cn/) · [hosted-ui.json](hosted-ui.json)

## 页面模块

247 个可被前端路由装载的 Vue 页面或子组件。组件文件名与路由 URL 分列，实际菜单还依赖服务端下发以及当前账号。

| 构建中的 Vue 模块名 | 对应 JS |
| --- | --- |
| `../pages/Error404.vue` | CKTX1gwA.js |
| `../pages/ErrorNotFound.vue` | BJPicmNC.js |
| `../pages/IndexPage.vue` | qI2AZoK1.js |
| `../pages/TwoFaValidation.vue` | BZjM_7Xu.js |
| `../pages/agentIp/SearchFilter.vue` | CJQOjWWq.js |
| `../pages/agentIp/batchAddProxy.vue` | DB8un48e.js |
| `../pages/agentIp/batchExtractIp.vue` | B2AoJVML.js |
| `../pages/agentIp/batchUpdateAgent.vue` | DkrNx1b9.js |
| `../pages/agentIp/batchUpdateDisposition.vue` | CXcodEMd.js |
| `../pages/agentIp/bindingBrowsers.vue` | DLv02Sqg.js |
| `../pages/agentIp/btns/DoveProxyBtn.vue` | CafTJOB_.js |
| `../pages/agentIp/btns/Ip123Btn.vue` | D1Ti9PxJ.js |
| `../pages/agentIp/btns/IpIdeaBtn.vue` | Bl0xhK4d.js |
| `../pages/agentIp/btns/IpfoxyBtn.vue` | DdOj3P4m.js |
| `../pages/agentIp/btns/IphtmlBtn.vue` | cAVY2g6u.js |
| `../pages/agentIp/btns/IpipgoBtn.vue` | yI4CwCu4.js |
| `../pages/agentIp/btns/RolaBtn.vue` | CUAg7VGf.js |
| `../pages/agentIp/btns/SkyBtn.vue` | B1PerKJY.js |
| `../pages/agentIp/btns/Socks5ioBtn.vue` | B51-1oON.js |
| `../pages/agentIp/btns/lunaBtn.vue` | CKO1htj4.js |
| `../pages/agentIp/btns/pias5Btn.vue` | BU3veLXi.js |
| `../pages/agentIp/couponManagement.vue` | De9XOkAh.js |
| `../pages/agentIp/index.vue` | D7y4XVj1.js |
| `../pages/agentIp/management.vue` | BbSkc4Q5.js |
| `../pages/agentIp/newChineseRecommend.vue` | 5w61sWF_.js |
| `../pages/agentIp/newRecommend.vue` | DXxgC37f.js |
| `../pages/agentIp/proxyInfo.vue` | CiquAc71.js |
| `../pages/agentIp/updateProxy.vue` | B_eW-wIz.js |
| `../pages/agentIp/updateRemark.vue` | Bd16Dil3.js |
| `../pages/authorized-login.vue` | Ap1ar-pX.js |
| `../pages/browser/BatchIpCheckDialog.vue` | CpGuZ9sa.js |
| `../pages/browser/BatchOpenProgress.vue` | D9SeB6mG.js |
| `../pages/browser/BatchRandomProxyDialog.vue` | DtG8CWI-.js |
| `../pages/browser/BatchUpdate.vue` | B8u8b2tk.js |
| `../pages/browser/BatchUpdateBrowserAndFingerprint.vue` | 0l5MwvD9.js |
| `../pages/browser/CookieRobot.vue` | DoMb1Uhw.js |
| `../pages/browser/CorrectChannel.vue` | BFpUpnIY.js |
| `../pages/browser/CustomColumn.vue` | DYtJPpkA.js |
| `../pages/browser/ExtractIpProgress.vue` | 6YGS7wjg.js |
| `../pages/browser/FingerprintWithCheckbox.vue` | Cq3_evgX.js |
| `../pages/browser/OpeningProgress.vue` | BSvLsar5.js |
| `../pages/browser/Preference.vue` | DTOdvSOb.js |
| `../pages/browser/ProxyDiffUpdate.vue` | zjf8y819.js |
| `../pages/browser/ProxyStatusCheck.vue` | DR3uOXA3.js |
| `../pages/browser/ProxyUpdate.vue` | CHM0Em4D.js |
| `../pages/browser/ProxyUpdateWrap.vue` | Bn3m9J_w.js |
| `../pages/browser/ResetWindowBounds.vue` | DIRb7kl5.js |
| `../pages/browser/SearchFilter.vue` | B4ITXBi0.js |
| `../pages/browser/ShareBrowser.vue` | BSByX0Ui.js |
| `../pages/browser/UpgradeReminderPopover.vue` | vlh6kKlt.js |
| `../pages/browser/fingerprint.vue` | B9NyYbBM.js |
| `../pages/browser/importBrowser.vue` | BfbSbYar.js |
| `../pages/browser/importCookies.vue` | Di9Nf7X6.js |
| `../pages/browser/index.vue` | Dn6qVVrD.js |
| `../pages/browser/reopenAtPos.vue` | BCpzHiSe.js |
| `../pages/browser/synchronizer/SynchronizerDesktopDragRegion.vue` | DP-O67vB.js |
| `../pages/browser/synchronizer/SynchronizerDesktopToolbar.vue` | BCrv4jKl.js |
| `../pages/browser/synchronizer/SynchronizerPanel.vue` | DlvALhtk.js |
| `../pages/browser/synchronizer/SynchronizerSettingsForm.vue` | CWGW60R6.js |
| `../pages/browser/synchronizer/SynchronizerSettingsModal.vue` | BLm35-Gh.js |
| `../pages/browser/synchronizer/SynchronizerShortcutRows.vue` | B2kXs0Qi.js |
| `../pages/browser/synchronizer/SynchronizerTagPanel.vue` | CiRiY-zW.js |
| `../pages/browser/synchronizer/SynchronizerTextPanel.vue` | Cxbx0TbT.js |
| `../pages/browser/synchronizer/SynchronizerWindowPanel.vue` | tSkRCpDU.js |
| `../pages/browser/synchronizer/SynchronizerWindowPanelPage.vue` | Dn-nIOTa.js |
| `../pages/browser/synchronizer/desktop.vue` | DQAoamOZ.js |
| `../pages/browser/synchronizer/index.vue` | C8mLQKN0.js |
| `../pages/browser/updateBrowser.vue` | 17wImcrV.js |
| `../pages/cloudComputer/CustomColumn.vue` | DmYJvCzD.js |
| `../pages/cloudComputer/MessageNotification.vue` | rsNclWNo.js |
| `../pages/cloudComputer/ProxyUpdate.vue` | T8RRjYQa.js |
| `../pages/cloudComputer/SearchFilter.vue` | C-_7j-ID.js |
| `../pages/cloudComputer/buyCloudComputer.vue` | By_iHOox.js |
| `../pages/cloudComputer/changeCloudComputerBandwidth.vue` | CBror9b2.js |
| `../pages/cloudComputer/changeCloudComputerConfig.vue` | euxPDgYJ.js |
| `../pages/cloudComputer/index.vue` | CnWHtl8x.js |
| `../pages/cloudComputer/renewCloudComputer.vue` | BusyrTEq.js |
| `../pages/computingPower/SearchFilter.vue` | BQqjJkre.js |
| `../pages/computingPower/computingChange.vue` | GqXQgC0j.js |
| `../pages/computingPower/computingRenew.vue` | C-7nsV1t.js |
| `../pages/computingPower/index.vue` | 53_A5d4l.js |
| `../pages/cost/BalanceAlarmSetup.vue` | CuCIwUhW.js |
| `../pages/cost/CheckoutPageShell.vue` | R_5RnDNL.js |
| `../pages/cost/CloudDriveBillDetail.vue` | BTAC-aia.js |
| `../pages/cost/PaymentChannelBlock.vue` | BqvTAogt.js |
| `../pages/cost/SearchFilter.vue` | CV51ykY3.js |
| `../pages/cost/TransactionRecordsTable.vue` | Dw2_Apfb.js |
| `../pages/cost/activate.vue` | BJ-GQwex.js |
| `../pages/cost/billDetail.vue` | CsENgiU2.js |
| `../pages/cost/change.vue` | DKxLgcA8.js |
| `../pages/cost/cloudDirMonthList.vue` | rpQb8qh2.js |
| `../pages/cost/coupon.vue` | T7EsG1um.js |
| `../pages/cost/couponValid.vue` | DaF8dcBw.js |
| `../pages/cost/extraUsers.vue` | DIMPBmh9.js |
| `../pages/cost/index.vue` | ipJUb6-7.js |
| `../pages/cost/monthList.vue` | Bq1jv5Np.js |
| `../pages/cost/paidNotReceivedTable.vue` | BS9VPypl.js |
| `../pages/cost/paymentWrap.vue` | DfLhvBJo.js |
| `../pages/cost/phoneChange.vue` | B4iLLLKi.js |
| `../pages/cost/phoneMonthList.vue` | KYJzEh1s.js |
| `../pages/cost/points.vue` | DMTxGF2c.js |
| `../pages/cost/recharge.vue` | Q2OIYu25.js |
| `../pages/cost/rechargeOnline.vue` | W_-1I8Ds.js |
| `../pages/cost/renew.vue` | DQ1BqHXA.js |
| `../pages/cost/transactionRecords.vue` | CXcGDNuU.js |
| `../pages/dashboard/SkinGuideDialog.vue` | Bx99U9Vh.js |
| `../pages/dashboard/groupControl.vue` | DpBAxrhs.js |
| `../pages/dashboard/index.vue` | bQj1nW5y.js |
| `../pages/environment/AdbInfoTemplate.vue` | D0rh7oKE.js |
| `../pages/environment/AppleBuyDialog.vue` | DynssK8D.js |
| `../pages/environment/AppleBuyNoticeDialog.vue` | mGjmtYo7.js |
| `../pages/environment/AppleRenewDialog.vue` | ieOC-k6K.js |
| `../pages/environment/BatchOpenProgress.vue` | DiJX-Qvc.js |
| `../pages/environment/CloudDriveUploadDialog.vue` | CYrvLutI.js |
| `../pages/environment/CustomColumn.vue` | BxQ91nRX.js |
| `../pages/environment/Fingerprint.vue` | BB3v6F7b.js |
| `../pages/environment/MessageNotification.vue` | z2bLY7O5.js |
| `../pages/environment/PhonePreference.vue` | DfI52qz8.js |
| `../pages/environment/PhoneProxyUpdate.vue` | DZamiVt3.js |
| `../pages/environment/PlatformBar.vue` | BPPPO2jB.js |
| `../pages/environment/SearchFilter.vue` | azIGY9N9.js |
| `../pages/environment/SharePhone.vue` | DwZiCXGj.js |
| `../pages/environment/android/daily.vue` | BxMKHOun.js |
| `../pages/environment/android/package.vue` | DiFrZ-jj.js |
| `../pages/environment/apple/index.vue` | CcXb_4Pt.js |
| `../pages/environment/batchUpdatePhone.vue` | CKbUZCSe.js |
| `../pages/environment/cloudDrive.vue` | C4BwUCJF.js |
| `../pages/environment/cloudDriveChange.vue` | DRlb75wO.js |
| `../pages/environment/environmentChange.vue` | D2Bpuu6m.js |
| `../pages/environment/environmentRenew.vue` | BqxsbZre.js |
| `../pages/environment/index.vue` | JhQ8DkdQ.js |
| `../pages/environment/iosIndex.vue` | RtGD0h7H.js |
| `../pages/environment/layout.vue` | WDwUnEoK.js |
| `../pages/environment/routerView.vue` | CnAfgrB4.js |
| `../pages/environment/updatePhone.vue` | BHPjEmz0.js |
| `../pages/extensions/SearchFilter.vue` | 7hO97_OZ.js |
| `../pages/extensions/extensionsSetting.vue` | LFasjaF9.js |
| `../pages/extensions/index.vue` | IAs2f0D_.js |
| `../pages/extensions/list.vue` | BdvoZvLi.js |
| `../pages/extensions/pinToToolbar.vue` | pZcRDfsi.js |
| `../pages/extensions/routerView.vue` | lIzFCZEl.js |
| `../pages/forgetAccount.vue` | By1iNnal.js |
| `../pages/group/SearchFilter.vue` | bH0ZuHA2.js |
| `../pages/group/appMarket.vue` | Carsv2ox.js |
| `../pages/group/browser.vue` | fC58T5Vg.js |
| `../pages/group/cloudComputer.vue` | 3GWtlAzg.js |
| `../pages/group/environment.vue` | Cah0Os-N.js |
| `../pages/group/index.vue` | CD1R1tsN.js |
| `../pages/group/phone.vue` | CskQvqbN.js |
| `../pages/group/preinstallLogs.vue` | D_msWM9G.js |
| `../pages/group/preinstalled.vue` | tNLm2GsN.js |
| `../pages/group/uploadApk.vue` | Dsu1qMrZ.js |
| `../pages/index.vue` | BlESCTdd.js |
| `../pages/index/Index.vue` | BA6-gE3T.js |
| `../pages/login.vue` | B311CQIM.js |
| `../pages/logs/LocalDBSearchFilter.vue` | DTB1xv-H.js |
| `../pages/logs/LoginLogsSearchFilter.vue` | CaorIo_v.js |
| `../pages/logs/SearchFilter.vue` | B8Ftbluo.js |
| `../pages/logs/index.vue` | Bw3vB3wk.js |
| `../pages/logs/localDB.vue` | DEN-yWXE.js |
| `../pages/logs/loginLogs.vue` | CJ4GhaA3.js |
| `../pages/logs/newLogs.vue` | XCSrUrxv.js |
| `../pages/policy/agreement.vue` | BAciuWCx.js |
| `../pages/policy/agreementEn.vue` | QG7bLQPQ.js |
| `../pages/policy/agreementRu.vue` | Iv6CrE3Y.js |
| `../pages/policy/logOffPolicy.vue` | DB1V3NbT.js |
| `../pages/policy/privacy.vue` | CY0uqxuV.js |
| `../pages/policy/privacyEn.vue` | BWSo0JY-.js |
| `../pages/policy/privacyRu.vue` | hmEzT_XG.js |
| `../pages/profile/CancellationConditions.vue` | 9ljsAK5V.js |
| `../pages/profile/addPasswordDialog.vue` | Dmex33FH.js |
| `../pages/profile/authentication/enterPrise.vue` | CMTgviP_.js |
| `../pages/profile/authentication/index.vue` | BHl2OPSq.js |
| `../pages/profile/authentication/realnameAuth.vue` | Bql9EFTK.js |
| `../pages/profile/emailDialog.vue` | B4KHq4O8.js |
| `../pages/profile/index.vue` | By1kgiix.js |
| `../pages/profile/passwordDialog.vue` | uB_XAXYM.js |
| `../pages/profile/passwordForm.vue` | Bz_QO0Yb.js |
| `../pages/profile/routerView.vue` | BeF2KpPO.js |
| `../pages/profile/telDialog.vue` | YLg9TKRT.js |
| `../pages/profile/twoFA.vue` | l7NR2Mrp.js |
| `../pages/promotion/PromotionDetails.vue` | dUwr-P0x.js |
| `../pages/promotion/SearchFilter.vue` | C0A9WjQz.js |
| `../pages/promotion/immediatePromotion.vue` | DMyrJLQA.js |
| `../pages/promotion/index-old.vue` | Xjeg5NgW.js |
| `../pages/promotion/index.vue` | CN3MonNN.js |
| `../pages/promotion/inviteCode.vue` | Be2ZPlLz.js |
| `../pages/promotion/inviteDialog.vue` | wYDDBng2.js |
| `../pages/promotion/promotionPolicy.vue` | DTLjjmMO.js |
| `../pages/promotion/records.vue` | Bj57Vdh4.js |
| `../pages/promotion/withdraw.vue` | C4Dtn0VF.js |
| `../pages/recycle/SearchFilter.vue` | DUT9qZdi.js |
| `../pages/recycle/index.vue` | BoeYk3gi.js |
| `../pages/register.vue` | Bp01yCBG.js |
| `../pages/resetPass/index.vue` | F6rR5WYH.js |
| `../pages/resetPass/resetPassForm.vue` | DofPRQz-.js |
| `../pages/rpa/browser/ConcurrentForm.vue` | CVlvfVBt.js |
| `../pages/rpa/browser/Logs.vue` | DKB_ODri.js |
| `../pages/rpa/browser/TaskForm.vue` | ByFAtQRe.js |
| `../pages/rpa/browser/index.vue` | PtR6vGap.js |
| `../pages/rpa/index.vue` | BjRkpYDp.js |
| `../pages/rpa/phone/StartTimePicker.vue` | BWLh7T5B.js |
| `../pages/rpa/phone/TaskBasicInfo.vue` | CDbeP8OA.js |
| `../pages/rpa/phone/TaskEnvironmentBinding.vue` | 9LOXdvOT.js |
| `../pages/rpa/phone/index.vue` | CTvruAS_.js |
| `../pages/rpa/phone/phoneTask.vue` | D01JrXlu.js |
| `../pages/rpa/phone/phoneTaskDetail.vue` | BJmkCL3K.js |
| `../pages/rpa/phone/routerView.vue` | ByJPHYIx.js |
| `../pages/rpa/routerView.vue` | BIznRoRw.js |
| `../pages/setting/AbortImageWhitelist.vue` | DOk9YjvA.js |
| `../pages/setting/ApiToken.vue` | o1BS7voz.js |
| `../pages/setting/AutoPaste.vue` | XvASosgY.js |
| `../pages/setting/Bookmarks.vue` | C9G77Hci.js |
| `../pages/setting/BrowserPreference.vue` | BBnImohb.js |
| `../pages/setting/CloseSetting.vue` | CMEErYey.js |
| `../pages/setting/CompatibleApiDialog.vue` | 0aA1aHwm.js |
| `../pages/setting/CustomTags.vue` | BpgKLNgn.js |
| `../pages/setting/EmployeeAccessLimit.vue` | CgLU0gdr.js |
| `../pages/setting/FingerprintPreference.vue` | Befu7MNe.js |
| `../pages/setting/IpWhitelist.vue` | DpUO6L1Y.js |
| `../pages/setting/LocalAPIWhitelist.vue` | Bn6ZGL79.js |
| `../pages/setting/LocalApi.vue` | DI1zNKWU.js |
| `../pages/setting/McpSection.vue` | CnZgHWpp.js |
| `../pages/setting/OpenBrowser.vue` | rwJoYaON.js |
| `../pages/setting/PageZoom.vue` | kD8_ZZ_b.js |
| `../pages/setting/ProcessProtect.vue` | Dj-wGhgt.js |
| `../pages/setting/ProxyForm.vue` | VDmydwYp.js |
| `../pages/setting/SaveAndDownDir.vue` | C0jK3kww.js |
| `../pages/setting/ScrollNav.vue` | C8wb24Ne.js |
| `../pages/setting/SettingGroupPage.vue` | CvwCn2kg.js |
| `../pages/setting/SourceNoProxy.vue` | J8RDFg7U.js |
| `../pages/setting/SysProxy.vue` | CePYrI6t.js |
| `../pages/setting/TouchEmulatorCursorColor.vue` | C5lfhxLu.js |
| `../pages/setting/WebsiteProhibit.vue` | DqLJgtFq.js |
| `../pages/setting/WebsitesCredentials.vue` | DHYWSnz0.js |
| `../pages/setting/WindowArrangeShortcuts.vue` | BAapY6FX.js |
| `../pages/setting/basePage.vue` | CG1FUvAH.js |
| `../pages/setting/globalPage.vue` | CUb_zM8S.js |
| `../pages/setting/index.vue` | FU8JdP8v.js |
| `../pages/setting/pageFooter.vue` | H25QfPJE.js |
| `../pages/setting/phoneSetting.vue` | DP4awdpG.js |
| `../pages/setting/proxyPage.vue` | CtNUxs5B.js |
| `../pages/sms/index.vue` | gFO3kDnn.js |
| `../pages/user/SearchFilter.vue` | CXugfAHI.js |
| `../pages/user/index.vue` | C3EEZPwM.js |
| `../pages/user/roles.vue` | DQKF2Qu8.js |
| `../pages/user/rolesDialog.vue` | DI7PbsV7.js |

## 静态路由声明

相对子路由和空路径保留原值。层级组装和按权限添加的条目会影响实际 URL。

| 路由片段 | 路由名 | 构建入口偏移 |
| --- | --- | --- |
| `/login` | LoginLayout | 113851 |
| （空子路由） | Login | 113995 |
| `/register` | RegisterLayout | 114129 |
| （空子路由） | Register | 114279 |
| `/reset-pass` | ResetLayout | 114419 |
| （空子路由） | ResetPass | 114568 |
| `/forget-account` | ForgetAccountLayout | 114700 |
| （空子路由） | ForgetAccount | 114861 |
| `/authorized-login` | AuthorizedLogin | 114989 |
| `/browser/synchronizer/desktop` | BrowserSynchronizerDesktop | 115132 |
| `/:catchAll(.*)*` | — | 115390 |
| `rpa` | Rpa | 248762 |
| `index` | RpaBrowser | 248888 |
| `phone` | RpaPhone | 249000 |
| `index` | RpaPhoneIndex | 249142 |
| `phoneTask` | RpaPhoneTask | 249200 |
| `phoneTaskDetail` | RpaPhoneTaskDetail | 249271 |
| `environment` | environment | 249384 |
| `android/daily` | EnvAndroidDaily | 249532 |
| `android/package` | EnvAndroidPackage | 249702 |
| `apple` | EnvApple | 249880 |
| `cloudDrive` | EnvironmentCloudDrive | 250003 |
| `browser/synchronizer` | BrowserSynchronizer | 250777 |
| `profile` | Profile | 251006 |
| `index` | ProfileIndex | 251145 |
| `authentication` | Authentication | 251257 |
| `computingPower` | computingPower | 251397 |
| `promotion/details` | PromotionDetails | 251551 |
| `promotion/records` | PromotionRecords | 251754 |
| `promotion/invite-code` | InviteCode | 251929 |
| `promotion/immediate-promotion` | ImmediatePromotion | 252122 |
| `cost/points` | Points | 252297 |
| `cost/transaction-records` | TransactionRecords | 252495 |
| `cost/recharge` | CostRecharge | 252695 |
| `cost/activate` | CostActivate | 252925 |
| `cost/env-activate` | CostEnvActivate | 253201 |
| `cost/env-change` | CostEnvChange | 253493 |
| `cost/env-renew` | CostEnvRenew | 253781 |
| `cost/change` | CostChange | 254057 |
| `cost/extra-users` | CostExtraUsers | 254329 |
| `cost/renew` | CostRenew | 254588 |
| `cost/cloud-drive-change` | CostCloudDriveChange | 254857 |
| `cost/cloud-drive-renew` | CostCloudDriveRenew | 255150 |
| `computingPower/buy` | ComputingBuy | 255441 |
| `computingPower/renew` | ComputingRenew | 255729 |
| `environment/buy-cloud-phone` | BuyCloudPhone | 256013 |
| `environment/renew-cloud-phone` | RenewCloudPhone | 256311 |
| `cloudComputer/buy-cloud-computer` | BuyCloudComputer | 256597 |
| `cloudComputer/change-cloud-computer` | ChangeCloudComputer | 256871 |
| `cloudComputer/change-cloud-computer-bandwidth` | ChangeCloudComputerBandwidth | 257147 |
| `cloudComputer/renew-cloud-computer` | RenewCloudComputer | 257434 |
| `environmentdaily` | environmentdaily | 257750 |
| `dashboard` | Dashboard | 257917 |
| `/` | MainLayout | 258149 |

## 前端 HTTP 调用候选

共 478 处，按原文 HTTP 方法与路径模板归并为 473 组。其中既有桌面本地调用，也有云端业务调用。配置对象和方法调用是静态证据。原留待核对的 27 处 URL 未定值请求与 9 处 HTTP 方法未知的 URL 属性已完成 R01 逐条核对（36 项中已静态确认 29 项、仍待核 7 项），详见文末 [R01 动态请求与未定方法 URL 核对](#r01-动态请求与未定方法-url-核对27--9) 与 [hosted-ui.json](hosted-ui.json)。

| 方法 | 路径模板 | 静态调用位置（脚本 @ 偏移） |
| --- | --- | --- |
| DELETE | `/v1/browserExtend` | BkQE5ELf.js @142 |
| DELETE | `/v1/browserGroupInfos` | D0Ubz2WY.js @287 |
| DELETE | `/v1/browserInfos` | Jo3xCB2x.js @213971 |
| DELETE | `/v1/browserTags` | Jo3xCB2x.js @216601 |
| DELETE | `/v1/browsershare` | BSByX0Ui.js @3750 |
| DELETE | `/v1/cloudcomputer/group` | D0Ubz2WY.js @1033 |
| DELETE | `/v1/cloudcomputer/instance` | DLMeqhIJ.js @2372 |
| DELETE | `/v1/cloudcomputer/tag` | DLMeqhIJ.js @292 |
| DELETE | `/v1/cloudphone/cloudPhoneTags` | Jo3xCB2x.js @203121 |
| DELETE | `/v1/cloudphone/cloudPhonesComputationalPower` | 6ecq4I-t.js @585 |
| DELETE | `/v1/cloudphone/cloudPhonesFileUploads` | CbgOXSf2.js @709 |
| DELETE | `/v1/cloudphone/cloudPhonesGroupInfo` | D0Ubz2WY.js @612 |
| DELETE | `/v1/cloudphone/cloudPhonesPreinstallation` | Jo3xCB2x.js @202409 |
| DELETE | `/v1/cloudphone/cloudPhonesShares` | CbgOXSf2.js @235 |
| DELETE | `/v1/cloudphone/ios` | Jo3xCB2x.js @454212 |
| DELETE | `/v1/cloudphone/ios/cloudPhoneTags` | Jo3xCB2x.js @455046 |
| DELETE | `/v1/cloudphone/ios/cloudPhonesShares` | Jo3xCB2x.js @454380 |
| DELETE | `/v1/proxyTags` | D4wwhWnP.js @2640 |
| DELETE | `/v1/proxymanage` | D4wwhWnP.js @565 |
| DELETE | `/v1/rpaTask/deleteTask` | t-K3-ZG0.js @354 |
| DELETE | `/v1/sysRoles` | DI7PbsV7.js @301 |
| DELETE | `/v1/sysUserSecondaryInviteCodes` | Bcc2kfTb.js @1098 |
| DELETE | `/v1/sysUsers` | Jo3xCB2x.js @330844 |
| GET | `/third/confirm` | Jo3xCB2x.js @198983 |
| GET | `/third/login/search` | Jo3xCB2x.js @208120 |
| GET | `/third/user/message` | Jo3xCB2x.js @199217 |
| GET | `/users/closeSoft` | Jo3xCB2x.js @332070 |
| GET | `/users/currentUser` | Jo3xCB2x.js @208671 |
| GET | `/users/getEquipmentAssetsStatistics` | Jo3xCB2x.js @331059 |
| GET | `/users/logout` | Jo3xCB2x.js @331654 |
| GET | `/v1/apis/getServiceTimes` | Jo3xCB2x.js @469062 |
| GET | `/v1/balance-alert/settings` | Jo3xCB2x.js @259220 |
| GET | `/v1/browserGroupInfos/{…}` | D0Ubz2WY.js @364 |
| GET | `/v1/browserInfos/getOpen/{…}` | Jo3xCB2x.js @213894 |
| GET | `/v1/browserInfos/{…}` | Jo3xCB2x.js @213825 |
| GET | `/v1/browserTags/browser/{…}` | Jo3xCB2x.js @216674 |
| GET | `/v1/browserTags/getBrowserALLTags` | Jo3xCB2x.js @216760 |
| GET | `/v1/cloudcomputer/area/withRegions/{…}` | DLMeqhIJ.js @863 |
| GET | `/v1/cloudcomputer/bandwidth/enabled` | DLMeqhIJ.js @1202 |
| GET | `/v1/cloudcomputer/group/{…}` | D0Ubz2WY.js @1194 |
| GET | `/v1/cloudcomputer/instance/generateRemoteToken/{…}` | DLMeqhIJ.js @2187 |
| GET | `/v1/cloudcomputer/instance/{…}` | DLMeqhIJ.js @2454 |
| GET | `/v1/cloudcomputer/order/getMonthDiscountsByUserCurrency` | DLMeqhIJ.js @3099 |
| GET | `/v1/cloudcomputer/order/getUnitPrices` | DLMeqhIJ.js @1111 |
| GET | `/v1/cloudcomputer/tag/all` | DLMeqhIJ.js @471 |
| GET | `/v1/cloudcomputer/tag/cloudComputer/{…}` | DLMeqhIJ.js @369 |
| GET | `/v1/cloudphone/cloudDrivePackages/expireRemind` | Jo3xCB2x.js @201139 |
| GET | `/v1/cloudphone/cloudDrivePackages/list` | Jo3xCB2x.js @204629 |
| GET | `/v1/cloudphone/cloudDrivePackages/my` | Jo3xCB2x.js @204813 |
| GET | `/v1/cloudphone/cloudPhoneTags/cloudPhone/{…}` | Jo3xCB2x.js @203208 |
| GET | `/v1/cloudphone/cloudPhoneTags/getCloudPhoneAllTags` | Jo3xCB2x.js @203311 |
| GET | `/v1/cloudphone/cloudPhonesEvn/checkBinding/{…}` | Jo3xCB2x.js @201242 |
| GET | `/v1/cloudphone/cloudPhonesEvn/{…}` | Jo3xCB2x.js @199896 |
| GET | `/v1/cloudphone/cloudPhonesGroupInfo/{…}` | D0Ubz2WY.js @434 |
| GET | `/v1/cloudphone/cloudPhonesModels/getAllChannelsPhones` | 4B4XRQ78.js @977、6ecq4I-t.js @685 |
| GET | `/v1/cloudphone/ios/cloudPhoneTags/cloudPhone/{…}` | Jo3xCB2x.js @455425 |
| GET | `/v1/cloudphone/ios/cloudPhoneTags/getCloudPhoneAllTags` | Jo3xCB2x.js @455521 |
| GET | `/v1/cloudphone/ios/{…}` | Jo3xCB2x.js @453518 |
| GET | `/v1/cloudphone/rpa-task-schedule/{…}` | Jo3xCB2x.js @203932 |
| GET | `/v1/cloudphone/rpa/{…}` | Jo3xCB2x.js @204485 |
| GET | `/v1/cloudphone/rpaLog/task/{…}` | t-K3-ZG0.js @867 |
| GET | `/v1/globalbrowsersetting/{…}` | Jo3xCB2x.js @112901 |
| GET | `/v1/globalsetting/{…}` | Jo3xCB2x.js @112410 |
| GET | `/v1/promotionRanking/list` | Bcc2kfTb.js @1373 |
| GET | `/v1/proxyTags/getProxyALLTags` | D4wwhWnP.js @2708 |
| GET | `/v1/proxyTags/proxy/{…}` | D4wwhWnP.js @2826 |
| GET | `/v1/proxymanage/{…}` | D4wwhWnP.js @636 |
| GET | `/v1/rpaTask/getRpaTaskById` | t-K3-ZG0.js @268 |
| GET | `/v1/rpaTask/getTaskBrowserListByTaskId` | t-K3-ZG0.js @432 |
| GET | `/v1/sysMenus/getRouters/2` | Jo3xCB2x.js @250403 |
| GET | `/v1/sysPackages/currencyList` | Jo3xCB2x.js @470419 |
| GET | `/v1/sysPayRecords/isActivityActive` | Jo3xCB2x.js @259293 |
| GET | `/v1/sysRoles/{…}` | DI7PbsV7.js @1514 |
| GET | `/v1/sysUserAuthentications/checkUserCanAuthentication` | Jo3xCB2x.js @334923 |
| GET | `/v1/sysUserAuthentications/getAuthUser` | Jo3xCB2x.js @334116 |
| GET | `/v1/sysUserAuthentications/getAuthUserStatus` | Jo3xCB2x.js @334016 |
| GET | `/v1/sysUserAuthentications/getAuthorizationSigningStatus` | Jo3xCB2x.js @334405 |
| GET | `/v1/sysUserAuthentications/getCertificationStatus` | Jo3xCB2x.js @333919 |
| GET | `/v1/sysUserAuthentications/getCompanyCertificationInfo` | Jo3xCB2x.js @334822 |
| GET | `/v1/sysUserAuthentications/initiateReversePayment` | Jo3xCB2x.js @334619 |
| GET | `/v1/sysUserAuthentications/queryReversePaymentSchedule` | Jo3xCB2x.js @334304 |
| GET | `/v1/sysUserCoupon/getUsedCouponByUser` | CsuuJc8e.js @134 |
| GET | `/v1/sysUserSecondaryInviteCodes/getByUserId` | Bcc2kfTb.js @1275 |
| GET | `/v1/sysUsers/clearApiErrorLog` | Jo3xCB2x.js @332285 |
| GET | `/v1/sysUsers/getUserApiErrorLog` | Jo3xCB2x.js @332207 |
| GET | `/v1/sysUsers/getUserCurrentLoginInfo` | Jo3xCB2x.js @330976 |
| GET | `/v1/sysUsers/usernameVerify` | Jo3xCB2x.js @215940 |
| GET | `/v1/sysUsers/{…}` | Jo3xCB2x.js @330914 |
| GET | `/v1/todos/overview` | DZuyjqGi.js @435 |
| GET | `/v1/user/message/toplist` | Jo3xCB2x.js @332362 |
| GET | `/v1/user/message/unread/count` | B4q904J4.js @3131 |
| GET | `/v1/userPoints/summary` | Jo3xCB2x.js @259795 |
| GET | `v1/cloudcomputer/instance/expiration/warning` | DLMeqhIJ.js @3208 |
| GET | `v1/cloudphone/cloudPhonesEvn/oneClickNewMachine/{…}` | Jo3xCB2x.js @201470 |
| GET | `v1/cloudphone/cloudPhonesGlobalConfig/config` | Jo3xCB2x.js @201999 |
| POST | `/batchUpdateSort` | CArBNcBE.js @4986 |
| POST | `/browser/opened/ids` | Jo3xCB2x.js @70810 |
| POST | `/cache/delete` | Jo3xCB2x.js @72243 |
| POST | `/configs/all` | Jo3xCB2x.js @71964 |
| POST | `/configs/delete` | Jo3xCB2x.js @77065 |
| POST | `/configs/save` | Jo3xCB2x.js @72095 |
| POST | `/extralog/delete` | Jo3xCB2x.js @72385 |
| POST | `/extralog/list` | Jo3xCB2x.js @72312 |
| POST | `/logs/upload` | Jo3xCB2x.js @72665 |
| POST | `/phone/opened/configs` | Jo3xCB2x.js @72606 |
| POST | `/phone/qunkong/close` | Jo3xCB2x.js @459484 |
| POST | `/phone/qunkong/ids` | Jo3xCB2x.js @72535 |
| POST | `/phone/reconnect` | Jo3xCB2x.js @70950 |
| POST | `/synchronizer/input/clear` | Jo3xCB2x.js @73892 |
| POST | `/synchronizer/input/focused` | Jo3xCB2x.js @73830 |
| POST | `/synchronizer/input/paste` | Jo3xCB2x.js @73950 |
| POST | `/synchronizer/opened-by-version` | Jo3xCB2x.js @70880 |
| POST | `/synchronizer/pause` | Jo3xCB2x.js @74008 |
| POST | `/synchronizer/pause-status` | Jo3xCB2x.js @74113 |
| POST | `/synchronizer/restart` | Jo3xCB2x.js @73272 |
| POST | `/synchronizer/resume` | Jo3xCB2x.js @74060 |
| POST | `/synchronizer/shortcuts/register` | Jo3xCB2x.js @74172 |
| POST | `/synchronizer/start` | Jo3xCB2x.js @73107 |
| POST | `/synchronizer/stop` | Jo3xCB2x.js @73161 |
| POST | `/synchronizer/sync-browsers` | Jo3xCB2x.js @73212 |
| POST | `/synchronizer/tabs/close/active` | Jo3xCB2x.js @73523 |
| POST | `/synchronizer/tabs/close/blank` | Jo3xCB2x.js @73651 |
| POST | `/synchronizer/tabs/close/others` | Jo3xCB2x.js @73587 |
| POST | `/synchronizer/tabs/open` | Jo3xCB2x.js @73715 |
| POST | `/synchronizer/tabs/sync` | Jo3xCB2x.js @73773 |
| POST | `/synchronizer/window/active` | Jo3xCB2x.js @73327 |
| POST | `/synchronizer/window/minimize` | Jo3xCB2x.js @73393 |
| POST | `/synchronizer/window/uniform-size` | Jo3xCB2x.js @73457 |
| POST | `/third/auth/url` | Jo3xCB2x.js @198496 |
| POST | `/third/bind/auth/url` | Jo3xCB2x.js @198768 |
| POST | `/third/resetPassword/auth/url` | Jo3xCB2x.js @198625 |
| POST | `/updateAllSort` | CArBNcBE.js @4882 |
| POST | `/updateSort` | CArBNcBE.js @4811 |
| POST | `/users/checkCanLogOff` | Jo3xCB2x.js @335363 |
| POST | `/users/getSoftKefu` | Jo3xCB2x.js @211864 |
| POST | `/users/passwordModificationTime` | Jo3xCB2x.js @335023 |
| POST | `/users/sendSmsForLogOff` | Jo3xCB2x.js @335433 |
| POST | `/utils/openChildSession` | Jo3xCB2x.js @74240 |
| POST | `/utils/readexcel` | Jo3xCB2x.js @72463 |
| POST | `/utils/registerWindowBoundsShortcuts` | Jo3xCB2x.js @72799 |
| POST | `/utils/sendCommand` | Jo3xCB2x.js @73036 |
| POST | `/utils/setShortcut` | Jo3xCB2x.js @72726 |
| POST | `/utils/updateLocalServerAuthConfig` | Jo3xCB2x.js @74312 |
| POST | `/v1/agentip/checkIsRegisterPlatform` | D4wwhWnP.js @2418 |
| POST | `/v1/agentip/getIpIdeaUrl` | D4wwhWnP.js @1620 |
| POST | `/v1/agentip/getIpIdeaUser` | D4wwhWnP.js @1690 |
| POST | `/v1/agentip/sendDove` | D4wwhWnP.js @1554 |
| POST | `/v1/agentip/sendIpDeep` | D4wwhWnP.js @2349 |
| POST | `/v1/agentip/sendIpHtml` | D4wwhWnP.js @1829 |
| POST | `/v1/agentip/sendIpfoxy` | D4wwhWnP.js @1352 |
| POST | `/v1/agentip/sendIpipgo` | D4wwhWnP.js @1761 |
| POST | `/v1/agentip/sendRolaIp` | D4wwhWnP.js @1214 |
| POST | `/v1/agentip/sendSkyIp` | D4wwhWnP.js @1487 |
| POST | `/v1/agentip/sendip123` | D4wwhWnP.js @1420 |
| POST | `/v1/agentip/sendsocks5io` | D4wwhWnP.js @1282 |
| POST | `/v1/apis/getChannelIpInfo` | D4wwhWnP.js @2168 |
| POST | `/v1/apis/getIpInfo` | JFGcD4DY.js @211 |
| POST | `/v1/apis/ipStatus` | D4wwhWnP.js @2087 |
| POST | `/v1/apis/ipgeoMethod` | D4wwhWnP.js @1898 |
| POST | `/v1/balance-alert/settings` | Jo3xCB2x.js @259139 |
| POST | `/v1/bitpay/createQRCodes` | JFGcD4DY.js @58 |
| POST | `/v1/bitpay/queryOrder` | JFGcD4DY.js @136 |
| POST | `/v1/browserExtend` | BkQE5ELf.js @602 |
| POST | `/v1/browserExtend/extendSetting` | BkQE5ELf.js @1294 |
| POST | `/v1/browserExtend/getBrowserExtendUser` | BkQE5ELf.js @298 |
| POST | `/v1/browserExtend/getBrowserExtendUserAndBrowserId` | BkQE5ELf.js @426 |
| POST | `/v1/browserExtend/getBrowserInfosByExtendId` | Jo3xCB2x.js @216024 |
| POST | `/v1/browserExtend/getByExtendId` | BkQE5ELf.js @1209 |
| POST | `/v1/browserExtend/getExtendSettingByIds` | BkQE5ELf.js @1116 |
| POST | `/v1/browserExtend/list` | BkQE5ELf.js @66 |
| POST | `/v1/browserExtend/listHome` | BkQE5ELf.js @529 |
| POST | `/v1/browserExtend/ossALLDeletefile/{…}` | BkQE5ELf.js @870 |
| POST | `/v1/browserExtend/ossDeletefile` | Jo3xCB2x.js @215853 |
| POST | `/v1/browserExtend/ossFileIsExists` | BkQE5ELf.js @955 |
| POST | `/v1/browserExtend/ossIsExists/{…}` | BkQE5ELf.js @1035 |
| POST | `/v1/browserExtend/updateIsAll` | BkQE5ELf.js @215 |
| POST | `/v1/browserExtend/updateToolbarSettings` | BkQE5ELf.js @1457 |
| POST | `/v1/browserGroupInfos` | D0Ubz2WY.js @138 |
| POST | `/v1/browserGroupInfos/list` | D0Ubz2WY.js @58 |
| POST | `/v1/browserInfos` | Jo3xCB2x.js @213601 |
| POST | `/v1/browserInfos/batchAdd` | Jo3xCB2x.js @213744 |
| POST | `/v1/browserInfos/batchBackupCookie` | Jo3xCB2x.js @215308 |
| POST | `/v1/browserInfos/batchRandomUpdateBrowserProxy` | Jo3xCB2x.js @215495 |
| POST | `/v1/browserInfos/batchUpdateBrowserProxy` | D4wwhWnP.js @3221 |
| POST | `/v1/browserInfos/batchUpdateData` | Jo3xCB2x.js @213298 |
| POST | `/v1/browserInfos/batchUpdateIpCheckService` | Jo3xCB2x.js @213503 |
| POST | `/v1/browserInfos/batchUpdatePart` | Jo3xCB2x.js @215101 |
| POST | `/v1/browserInfos/batchUpdateProxy` | Jo3xCB2x.js @213414 |
| POST | `/v1/browserInfos/batchUpdateRemark` | Jo3xCB2x.js @214045 |
| POST | `/v1/browserInfos/batchUpdateSort` | Jo3xCB2x.js @216284 |
| POST | `/v1/browserInfos/deleteAllFromRecycleBin` | Jo3xCB2x.js @215005 |
| POST | `/v1/browserInfos/deleteCookieBak` | Jo3xCB2x.js @216372 |
| POST | `/v1/browserInfos/deleteForever` | Jo3xCB2x.js @213126 |
| POST | `/v1/browserInfos/deleteFromRecycle99` | Jo3xCB2x.js @213034 |
| POST | `/v1/browserInfos/downloadTpl` | Jo3xCB2x.js @214244 |
| POST | `/v1/browserInfos/export` | Jo3xCB2x.js @214135 |
| POST | `/v1/browserInfos/exportCookieText` | Jo3xCB2x.js @215189 |
| POST | `/v1/browserInfos/getBrowserInfosByAgentIpId` | D4wwhWnP.js @1990 |
| POST | `/v1/browserInfos/getByAgentIpId` | Jo3xCB2x.js @214821、D4wwhWnP.js @870 |
| POST | `/v1/browserInfos/getCookieBak` | Jo3xCB2x.js @215597 |
| POST | `/v1/browserInfos/getDeleteIds` | Jo3xCB2x.js @214920 |
| POST | `/v1/browserInfos/getOpenStatus` | Jo3xCB2x.js @214650 |
| POST | `/v1/browserInfos/getShareName` | BSByX0Ui.js @5721 |
| POST | `/v1/browserInfos/getUaAndWebGL` | Jo3xCB2x.js @215767 |
| POST | `/v1/browserInfos/list` | Jo3xCB2x.js @212794 |
| POST | `/v1/browserInfos/openOrClose` | Jo3xCB2x.js @214431 |
| POST | `/v1/browserInfos/recover` | Jo3xCB2x.js @212871 |
| POST | `/v1/browserInfos/recoverAll` | Jo3xCB2x.js @212951 |
| POST | `/v1/browserInfos/saveLastIp` | Jo3xCB2x.js @214519 |
| POST | `/v1/browserInfos/setCookieBak` | Jo3xCB2x.js @215682 |
| POST | `/v1/browserInfos/setMostCommon` | Jo3xCB2x.js @213212 |
| POST | `/v1/browserInfos/updateAllSort` | Jo3xCB2x.js @216122 |
| POST | `/v1/browserInfos/updateByAgentId` | D4wwhWnP.js @784 |
| POST | `/v1/browserInfos/updateCookie` | Jo3xCB2x.js @214736 |
| POST | `/v1/browserInfos/updateName` | Jo3xCB2x.js @214348 |
| POST | `/v1/browserInfos/updateSort` | Jo3xCB2x.js @216201 |
| POST | `/v1/browserTags` | Jo3xCB2x.js @216460 |
| POST | `/v1/browserTags/updateRelations` | Jo3xCB2x.js @216893 |
| POST | `/v1/browsershare` | BSByX0Ui.js @468 |
| POST | `/v1/browsershare/deleteShare` | BSByX0Ui.js @538 |
| POST | `/v1/browsershare/list` | BSByX0Ui.js @3329 |
| POST | `/v1/browsershare/removeShare` | BSByX0Ui.js @620 |
| POST | `/v1/cloudcomputer/billing/list` | Jo3xCB2x.js @258959 |
| POST | `/v1/cloudcomputer/group` | D0Ubz2WY.js @880 |
| POST | `/v1/cloudcomputer/group/list` | D0Ubz2WY.js @1112 |
| POST | `/v1/cloudcomputer/image/list` | DLMeqhIJ.js @1029 |
| POST | `/v1/cloudcomputer/instance/batchUpdateData` | DLMeqhIJ.js @1635 |
| POST | `/v1/cloudcomputer/instance/batchUpdateProxy` | DLMeqhIJ.js @1829 |
| POST | `/v1/cloudcomputer/instance/batchUpdateRemark` | DLMeqhIJ.js @1731 |
| POST | `/v1/cloudcomputer/instance/forceStop` | DLMeqhIJ.js @2097 |
| POST | `/v1/cloudcomputer/instance/list` | DLMeqhIJ.js @58 |
| POST | `/v1/cloudcomputer/instance/resetOs` | DLMeqhIJ.js @2828 |
| POST | `/v1/cloudcomputer/instance/restart` | DLMeqhIJ.js @2284 |
| POST | `/v1/cloudcomputer/instance/setAutoRenew` | DLMeqhIJ.js @2916 |
| POST | `/v1/cloudcomputer/instance/start` | DLMeqhIJ.js @1926 |
| POST | `/v1/cloudcomputer/instance/stop` | DLMeqhIJ.js @2012 |
| POST | `/v1/cloudcomputer/instance/updateName` | DLMeqhIJ.js @1465 |
| POST | `/v1/cloudcomputer/instance/updateSeq` | DLMeqhIJ.js @3009 |
| POST | `/v1/cloudcomputer/order/calculateBandwidthPrice` | DLMeqhIJ.js @2630 |
| POST | `/v1/cloudcomputer/order/calculatePrice` | DLMeqhIJ.js @1283 |
| POST | `/v1/cloudcomputer/order/calculateRenewPrice` | DLMeqhIJ.js @2731 |
| POST | `/v1/cloudcomputer/order/calculateUpgradePrice` | DLMeqhIJ.js @2531 |
| POST | `/v1/cloudcomputer/order/payByBalance` | DLMeqhIJ.js @1375 |
| POST | `/v1/cloudcomputer/spec/list` | DLMeqhIJ.js @948 |
| POST | `/v1/cloudcomputer/tag` | DLMeqhIJ.js @143 |
| POST | `/v1/cloudcomputer/tag/batchBind` | DLMeqhIJ.js @691 |
| POST | `/v1/cloudcomputer/tag/batchUnbind` | DLMeqhIJ.js @776 |
| POST | `/v1/cloudcomputer/tag/updateRelations` | DLMeqhIJ.js @600 |
| POST | `/v1/cloudphone/cloudDrivePackages/autoRenew` | Jo3xCB2x.js @204715 |
| POST | `/v1/cloudphone/cloudDrivePackages/payByBalance` | Jo3xCB2x.js @204897 |
| POST | `/v1/cloudphone/cloudDrivePackages/trial` | Jo3xCB2x.js @204999 |
| POST | `/v1/cloudphone/cloudPhoneTags` | Jo3xCB2x.js @202952 |
| POST | `/v1/cloudphone/cloudPhoneTags/batchBind` | Jo3xCB2x.js @203565 |
| POST | `/v1/cloudphone/cloudPhoneTags/batchUnbind` | Jo3xCB2x.js @203660 |
| POST | `/v1/cloudphone/cloudPhoneTags/updateRelations` | Jo3xCB2x.js @203464 |
| POST | `/v1/cloudphone/cloudPhones/checkRenewal` | CbgOXSf2.js @1107、6ecq4I-t.js @379 |
| POST | `/v1/cloudphone/cloudPhones/getChannelDiscounts` | 6ecq4I-t.js @896 |
| POST | `/v1/cloudphone/cloudPhones/proxyTesting` | CbgOXSf2.js @1200 |
| POST | `/v1/cloudphone/cloudPhonesApplicationMarket/getApplicationMarketList` | Jo3xCB2x.js @202732 |
| POST | `/v1/cloudphone/cloudPhonesBilling/list` | Jo3xCB2x.js @258865 |
| POST | `/v1/cloudphone/cloudPhonesComputationalPower/getComputationalPowerAllNumber` | 6ecq4I-t.js @1109 |
| POST | `/v1/cloudphone/cloudPhonesComputationalPower/getComputationalPowerAndEnvExpireRemind` | Jo3xCB2x.js @200999 |
| POST | `/v1/cloudphone/cloudPhonesComputationalPower/getRenewalList` | 6ecq4I-t.js @996 |
| POST | `/v1/cloudphone/cloudPhonesComputationalPower/list` | 6ecq4I-t.js @58 |
| POST | `/v1/cloudphone/cloudPhonesEvn` | Jo3xCB2x.js @200060 |
| POST | `/v1/cloudphone/cloudPhonesEvn/authenticationRestrictions` | Jo3xCB2x.js @201795 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateData` | Jo3xCB2x.js @199582 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateIpCheckService` | Jo3xCB2x.js @199785 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateProxy` | Jo3xCB2x.js @199683 |
| POST | `/v1/cloudphone/cloudPhonesEvn/batchUpdateRemark` | Jo3xCB2x.js @199479 |
| POST | `/v1/cloudphone/cloudPhonesEvn/close` | Jo3xCB2x.js @201358 |
| POST | `/v1/cloudphone/cloudPhonesEvn/enableOrDisable` | Jo3xCB2x.js @201694 |
| POST | `/v1/cloudphone/cloudPhonesEvn/export` | Jo3xCB2x.js @202091 |
| POST | `/v1/cloudphone/cloudPhonesEvn/getTrialFee` | Jo3xCB2x.js @335185 |
| POST | `/v1/cloudphone/cloudPhonesEvn/list` | Jo3xCB2x.js @199293 |
| POST | `/v1/cloudphone/cloudPhonesEvn/setAdb` | Jo3xCB2x.js @202213 |
| POST | `/v1/cloudphone/cloudPhonesEvn/setMostCommon` | Jo3xCB2x.js @200328 |
| POST | `/v1/cloudphone/cloudPhonesEvn/setTrialFee` | Jo3xCB2x.js @335274 |
| POST | `/v1/cloudphone/cloudPhonesEvn/updateName` | Jo3xCB2x.js @199383 |
| POST | `/v1/cloudphone/cloudPhonesEvn/updateSeq` | Jo3xCB2x.js @200233 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads` | CbgOXSf2.js @618 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads/isFileExist` | CbgOXSf2.js @898 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads/isFileMd5Exist` | CbgOXSf2.js @1001 |
| POST | `/v1/cloudphone/cloudPhonesFileUploads/list` | CbgOXSf2.js @802 |
| POST | `/v1/cloudphone/cloudPhonesGroupInfo` | D0Ubz2WY.js @791 |
| POST | `/v1/cloudphone/cloudPhonesGroupInfo/list` | D0Ubz2WY.js @518 |
| POST | `/v1/cloudphone/cloudPhonesPreinstallation/batch` | Jo3xCB2x.js @202508 |
| POST | `/v1/cloudphone/cloudPhonesPreinstallation/list` | Jo3xCB2x.js @210170 |
| POST | `/v1/cloudphone/cloudPhonesRegionPaymentInfo/list` | Jo3xCB2x.js @202305 |
| POST | `/v1/cloudphone/cloudPhonesRegions/list` | CbgOXSf2.js @1293 |
| POST | `/v1/cloudphone/cloudPhonesShares` | CbgOXSf2.js @58 |
| POST | `/v1/cloudphone/cloudPhonesShares/deleteShare` | CbgOXSf2.js @520 |
| POST | `/v1/cloudphone/cloudPhonesShares/getShareName` | CbgOXSf2.js @421 |
| POST | `/v1/cloudphone/cloudPhonesShares/list` | CbgOXSf2.js @144 |
| POST | `/v1/cloudphone/cloudPhonesShares/removeShare` | CbgOXSf2.js @323 |
| POST | `/v1/cloudphone/envPackage/calPayMoney` | Jo3xCB2x.js @200523 |
| POST | `/v1/cloudphone/envPackage/calRewPayMoney` | Jo3xCB2x.js @200903 |
| POST | `/v1/cloudphone/envPackage/commitPackagePay` | Jo3xCB2x.js @200616 |
| POST | `/v1/cloudphone/envPackage/envPackageList` | Jo3xCB2x.js @200427 |
| POST | `/v1/cloudphone/envPackage/openTrialPlan` | Jo3xCB2x.js @200714 |
| POST | `/v1/cloudphone/envPackage/renewPackage` | Jo3xCB2x.js @200809 |
| POST | `/v1/cloudphone/ios/batchUpdateGroup` | Jo3xCB2x.js @455856 |
| POST | `/v1/cloudphone/ios/batchUpdateIpCheckService` | Jo3xCB2x.js @453766 |
| POST | `/v1/cloudphone/ios/batchUpdateProxyInfo` | Jo3xCB2x.js @453671 |
| POST | `/v1/cloudphone/ios/batchUpdateRemark` | Jo3xCB2x.js @454120 |
| POST | `/v1/cloudphone/ios/close` | Jo3xCB2x.js @454040 |
| POST | `/v1/cloudphone/ios/cloudPhoneTags` | Jo3xCB2x.js @454957 |
| POST | `/v1/cloudphone/ios/cloudPhoneTags/batchBind` | Jo3xCB2x.js @455225 |
| POST | `/v1/cloudphone/ios/cloudPhoneTags/batchUnbind` | Jo3xCB2x.js @455324 |
| POST | `/v1/cloudphone/ios/cloudPhoneTags/updateRelations` | Jo3xCB2x.js @455672 |
| POST | `/v1/cloudphone/ios/cloudPhonesShares` | Jo3xCB2x.js @454288 |
| POST | `/v1/cloudphone/ios/cloudPhonesShares/deleteShare` | Jo3xCB2x.js @454474 |
| POST | `/v1/cloudphone/ios/cloudPhonesShares/getShareName` | Jo3xCB2x.js @454578 |
| POST | `/v1/cloudphone/ios/cloudPhonesShares/list` | Jo3xCB2x.js @454683 |
| POST | `/v1/cloudphone/ios/cloudPhonesShares/removeShare` | Jo3xCB2x.js @454780 |
| POST | `/v1/cloudphone/ios/getRenewalList` | Jo3xCB2x.js @455947 |
| POST | `/v1/cloudphone/ios/list` | Jo3xCB2x.js @453439 |
| POST | `/v1/cloudphone/ios/open` | Jo3xCB2x.js @455777 |
| POST | `/v1/cloudphone/ios/updateName` | Jo3xCB2x.js @453866 |
| POST | `/v1/cloudphone/ios/updateSeq` | Jo3xCB2x.js @453587 |
| POST | `/v1/cloudphone/preinstallation/logs/list` | Jo3xCB2x.js @202856 |
| POST | `/v1/cloudphone/rpa` | Jo3xCB2x.js @204556 |
| POST | `/v1/cloudphone/rpa-task-schedule` | Jo3xCB2x.js @203757 |
| POST | `/v1/cloudphone/rpa-task-schedule/batch-delete` | Jo3xCB2x.js @204384 |
| POST | `/v1/cloudphone/rpa-task-schedule/list` | Jo3xCB2x.js @204017 |
| POST | `/v1/cloudphone/rpa/list` | Jo3xCB2x.js @204110 |
| POST | `/v1/cloudphone/rpa/workflow/batch-delete` | Jo3xCB2x.js @204288 |
| POST | `/v1/cloudphone/rpaLog/taskList` | t-K3-ZG0.js @783 |
| POST | `/v1/globalproxysetting/findByUserIdAndProxyType` | Jo3xCB2x.js @112518 |
| POST | `/v1/globalproxysetting/findByUserIdAndProxyTypelist` | Jo3xCB2x.js @112621 |
| POST | `/v1/globalvaluesetting/getGlobalValue` | Jo3xCB2x.js @113349 |
| POST | `/v1/globalvaluesetting/getMainValueList` | Jo3xCB2x.js @335588 |
| POST | `/v1/globalvaluesetting/getValueList` | Jo3xCB2x.js @113139 |
| POST | `/v1/ipdeepVoucher/list` | D4wwhWnP.js @3145 |
| POST | `/v1/promotionShareRecords/getPromotionShareTotal` | Bcc2kfTb.js @631 |
| POST | `/v1/promotionShareRecords/list` | Bcc2kfTb.js @58 |
| POST | `/v1/proxyTags` | D4wwhWnP.js @2507 |
| POST | `/v1/proxyTags/batchBind` | D4wwhWnP.js @2989 |
| POST | `/v1/proxyTags/batchUnbind` | D4wwhWnP.js @3066 |
| POST | `/v1/proxyTags/getRandomUpdateProxyTagList` | Jo3xCB2x.js @215398 |
| POST | `/v1/proxyTags/updateRelations` | D4wwhWnP.js @2906 |
| POST | `/v1/proxymanage` | D4wwhWnP.js @226 |
| POST | `/v1/proxymanage/batchAdd` | D4wwhWnP.js @297 |
| POST | `/v1/proxymanage/batchCheckRepeatData` | D4wwhWnP.js @1125 |
| POST | `/v1/proxymanage/batchIp` | D4wwhWnP.js @967 |
| POST | `/v1/proxymanage/batchUpdate` | D4wwhWnP.js @1044 |
| POST | `/v1/proxymanage/export` | D4wwhWnP.js @391 |
| POST | `/v1/proxymanage/getRandomProxyIP` | D4wwhWnP.js @140 |
| POST | `/v1/proxymanage/list` | D4wwhWnP.js @66 |
| POST | `/v1/proxymanage/updateRemark` | D4wwhWnP.js @702 |
| POST | `/v1/rpaTask/add` | t-K3-ZG0.js @128 |
| POST | `/v1/rpaTask/getBrowserInfosByTaskId` | t-K3-ZG0.js @694 |
| POST | `/v1/rpaTask/list` | t-K3-ZG0.js @58 |
| POST | `/v1/rpaTask/modifyTaskBrowser` | t-K3-ZG0.js @530 |
| POST | `/v1/smsapi/againGetSmsNumber` | gFO3kDnn.js @23469 |
| POST | `/v1/smsapi/deleteSmsStatus` | gFO3kDnn.js @23704 |
| POST | `/v1/smsapi/getAllCountryByService` | gFO3kDnn.js @21605 |
| POST | `/v1/smsapi/getFailTongji` | gFO3kDnn.js @21262 |
| POST | `/v1/smsapi/getNumberList` | gFO3kDnn.js @20853 |
| POST | `/v1/smsapi/getService` | gFO3kDnn.js @20622 |
| POST | `/v1/smsapi/getSmsNumber` | gFO3kDnn.js @22569 |
| POST | `/v1/smsapi/setSmsSuccessStatus` | gFO3kDnn.js @23922 |
| POST | `/v1/sysDictionarys/getUsdRate` | Jo3xCB2x.js @260112 |
| POST | `/v1/sysDictionarys/list` | CWlilJmQ.js @81、CWlilJmQ.js @231 |
| POST | `/v1/sysLogs/newlist` | Btj1bF5A.js @124 |
| POST | `/v1/sysLogs/typelist` | Btj1bF5A.js @57 |
| POST | `/v1/sysMenus/getAllChildrenMenuList` | DI7PbsV7.js @979 |
| POST | `/v1/sysNotice/list` | Jo3xCB2x.js @332134 |
| POST | `/v1/sysOrderInfos` | 4B4XRQ78.js @705 |
| POST | `/v1/sysOrderInfos/retrieveUnpaidOrders` | Jo3xCB2x.js @259045 |
| POST | `/v1/sysPackageChangeRecords/calCloudPhonePayMoney` | 4B4XRQ78.js @1083、6ecq4I-t.js @793 |
| POST | `/v1/sysPackageChangeRecords/calExtraUserPayMoney` | 4B4XRQ78.js @776 |
| POST | `/v1/sysPackageChangeRecords/calPayMoney` | 4B4XRQ78.js @325 |
| POST | `/v1/sysPackageChangeRecords/calRewPayMoney` | 4B4XRQ78.js @418 |
| POST | `/v1/sysPackageChangeRecords/phonesBalancePayment` | 4B4XRQ78.js @1186 |
| POST | `/v1/sysPackageChangeRecords/renewPackage` | 4B4XRQ78.js @611 |
| POST | `/v1/sysPackageChangeRecords/userExtraUserDeal` | 4B4XRQ78.js @878 |
| POST | `/v1/sysPackageChangeRecords/userPackageDeal` | 4B4XRQ78.js @514 |
| POST | `/v1/sysPackageDetails/list` | 4B4XRQ78.js @139 |
| POST | `/v1/sysPackages/list` | 4B4XRQ78.js @65 |
| POST | `/v1/sysPayChannel/list` | Jo3xCB2x.js @332681 |
| POST | `/v1/sysPayRecords/calculateRechargeBudget` | Jo3xCB2x.js @259375 |
| POST | `/v1/sysRoles` | DI7PbsV7.js @2133 |
| POST | `/v1/sysRoles/list` | DI7PbsV7.js @230 |
| POST | `/v1/sysUserAuthentications/authUser` | Jo3xCB2x.js @333829 |
| POST | `/v1/sysUserAuthentications/enterpriseCertification4` | Jo3xCB2x.js @334716 |
| POST | `/v1/sysUserAuthentications/initiateAuthorizationSigning` | Jo3xCB2x.js @334509 |
| POST | `/v1/sysUserAuthentications/sendMsmToLegalPerson` | Jo3xCB2x.js @334202 |
| POST | `/v1/sysUserCoupon/getCouponCode` | CsuuJc8e.js @310 |
| POST | `/v1/sysUserCoupon/getCouponCodeState` | CsuuJc8e.js @395 |
| POST | `/v1/sysUserCoupon/getCouponCodeTrialfee` | CsuuJc8e.js @578 |
| POST | `/v1/sysUserCoupon/list` | CsuuJc8e.js @58 |
| POST | `/v1/sysUserCoupon/promotionCoupon` | Jo3xCB2x.js @332442 |
| POST | `/v1/sysUserCoupon/setUseCounponTrialfee` | CsuuJc8e.js @485 |
| POST | `/v1/sysUserCoupon/updateRemark` | CsuuJc8e.js @226 |
| POST | `/v1/sysUserSecondaryInviteCodes` | Bcc2kfTb.js @929 |
| POST | `/v1/sysUserSecondaryInviteCodes/checkUnique` | Bcc2kfTb.js @832 |
| POST | `/v1/sysUserSecondaryInviteCodes/getInviteCode` | Bcc2kfTb.js @733 |
| POST | `/v1/sysUserSecondaryInviteCodes/list` | Bcc2kfTb.js @1185 |
| POST | `/v1/sysUsers` | Jo3xCB2x.js @330709 |
| POST | `/v1/sysUsers/autoRenew` | Jo3xCB2x.js @332604 |
| POST | `/v1/sysUsers/checkUserPass` | Jo3xCB2x.js @331898 |
| POST | `/v1/sysUsers/closeSecondAuthenticator` | Jo3xCB2x.js @333022 |
| POST | `/v1/sysUsers/getChildUseid` | Jo3xCB2x.js @330352 |
| POST | `/v1/sysUsers/getGoogleAuthenticator` | Jo3xCB2x.js @332847 |
| POST | `/v1/sysUsers/getInviteUserList` | Bcc2kfTb.js @300 |
| POST | `/v1/sysUsers/getOSStoken` | BkQE5ELf.js @1379 |
| POST | `/v1/sysUsers/isCheckPwd` | Jo3xCB2x.js @333420 |
| POST | `/v1/sysUsers/isDivertPwd` | Jo3xCB2x.js @333499 |
| POST | `/v1/sysUsers/list` | Jo3xCB2x.js @330280 |
| POST | `/v1/sysUsers/listSetSecendAuthStatus` | Jo3xCB2x.js @333579 |
| POST | `/v1/sysUsers/loginLog` | Btj1bF5A.js @197 |
| POST | `/v1/sysUsers/recover` | Jo3xCB2x.js @330551 |
| POST | `/v1/sysUsers/resetLocalToken` | Jo3xCB2x.js @333752 |
| POST | `/v1/sysUsers/setIsLocalToken/{…}` | Jo3xCB2x.js @333671 |
| POST | `/v1/sysUsers/setLanguage` | Jo3xCB2x.js @332524 |
| POST | `/v1/sysUsers/setSecendAuthStatus` | Jo3xCB2x.js @332760 |
| POST | `/v1/sysUsers/setSecondAuthenticator` | Jo3xCB2x.js @332931 |
| POST | `/v1/sysUsers/softHeartBeat` | Jo3xCB2x.js @331717 |
| POST | `/v1/sysUsers/updateStatusStop` | Jo3xCB2x.js @330466 |
| POST | `/v1/sysUsers/updateTimeZone` | Jo3xCB2x.js @335103 |
| POST | `/v1/sysUsers/updateUserFd` | Bcc2kfTb.js @384 |
| POST | `/v1/sysUsers/updateUserPwd` | Jo3xCB2x.js @330627 |
| POST | `/v1/sysUsers/withdrawApply` | Bcc2kfTb.js @142 |
| POST | `/v1/sysVersions/getContent` | Jo3xCB2x.js @461293 |
| POST | `/v1/user/message/list` | B4q904J4.js @3282 |
| POST | `/v1/userPoints/detail/list` | Jo3xCB2x.js @259555 |
| POST | `/v1/userPoints/product/list` | Jo3xCB2x.js @259472 |
| POST | `/v1/userPoints/redeem` | Jo3xCB2x.js @259719 |
| POST | `/v1/userPoints/redeem/list` | Jo3xCB2x.js @259637 |
| POST | `/v1/userPoints/redeem/use` | Jo3xCB2x.js @259865 |
| POST | `/v1/withdrawRecords/getBankRecord` | Bcc2kfTb.js @463 |
| POST | `/v1/withdrawRecords/getWithrawLimit` | Bcc2kfTb.js @549 |
| POST | `/v1/withdrawRecords/list` | Bcc2kfTb.js @222 |
| POST | `v1/browserExtend/customExtensionList` | BkQE5ELf.js @672 |
| POST | `v1/cloudphone/cloudPhonesApplicationMarket/getApplicationKindList` | Jo3xCB2x.js @202611 |
| POST | `v1/cloudphone/cloudPhonesComputationalPower/getComputationalPowerTab` | Jo3xCB2x.js @201570 |
| POST | `v1/sysPayRecords/list` | Jo3xCB2x.js @258788 |
| PUT | `/complete` | DZuyjqGi.js @3934 |
| PUT | `/restore` | DZuyjqGi.js @4015 |
| PUT | `/v1/browserExtend` | BkQE5ELf.js @800 |
| PUT | `/v1/browserGroupInfos` | D0Ubz2WY.js @213 |
| PUT | `/v1/browserInfos` | Jo3xCB2x.js @213673 |
| PUT | `/v1/browserTags` | Jo3xCB2x.js @216531 |
| PUT | `/v1/cloudcomputer/group` | D0Ubz2WY.js @957 |
| PUT | `/v1/cloudcomputer/instance` | DLMeqhIJ.js @1556 |
| PUT | `/v1/cloudcomputer/tag` | DLMeqhIJ.js @218 |
| PUT | `/v1/cloudphone/cloudPhoneTags` | Jo3xCB2x.js @203037 |
| PUT | `/v1/cloudphone/cloudPhonesComputationalPower/modifyAutoRenew` | 6ecq4I-t.js @472 |
| PUT | `/v1/cloudphone/cloudPhonesComputationalPower/modifyName` | 6ecq4I-t.js @271 |
| PUT | `/v1/cloudphone/cloudPhonesComputationalPower/modifyRemark` | 6ecq4I-t.js @161 |
| PUT | `/v1/cloudphone/cloudPhonesEvn` | Jo3xCB2x.js @199976 |
| PUT | `/v1/cloudphone/cloudPhonesGlobalConfig` | Jo3xCB2x.js @201907 |
| PUT | `/v1/cloudphone/cloudPhonesGroupInfo` | D0Ubz2WY.js @703 |
| PUT | `/v1/cloudphone/ios` | Jo3xCB2x.js @454884 |
| PUT | `/v1/cloudphone/ios/cloudPhoneTags` | Jo3xCB2x.js @455137 |
| PUT | `/v1/cloudphone/ios/modifyAutoRenew` | Jo3xCB2x.js @453951 |
| PUT | `/v1/cloudphone/rpa-task-schedule` | Jo3xCB2x.js @203845 |
| PUT | `/v1/cloudphone/rpa-task-schedule/{…}/status/{…}` | Jo3xCB2x.js @204191 |
| PUT | `/v1/globalbrowsersetting` | Jo3xCB2x.js @113015 |
| PUT | `/v1/globalproxysetting` | Jo3xCB2x.js @112768 |
| PUT | `/v1/globalsetting` | Jo3xCB2x.js @112292 |
| PUT | `/v1/globalvaluesetting` | Jo3xCB2x.js @113636 |
| PUT | `/v1/proxyTags` | D4wwhWnP.js @2574 |
| PUT | `/v1/proxymanage` | D4wwhWnP.js @497 |
| PUT | `/v1/proxymanage/modifyProxyIpViewing` | D4wwhWnP.js @2261 |
| PUT | `/v1/rpaTask/modify` | t-K3-ZG0.js @197 |
| PUT | `/v1/rpaTask/modifyStatusById` | t-K3-ZG0.js @613 |
| PUT | `/v1/sysRoles` | DI7PbsV7.js @1911 |
| PUT | `/v1/sysUserSecondaryInviteCodes` | Bcc2kfTb.js @1014 |
| PUT | `/v1/sysUsers` | Jo3xCB2x.js @330777 |
| PUT | `/v1/user/message/read` | B4q904J4.js @3207 |
| PUT | `/v1/user/message/read/all` | B4q904J4.js @7714 |

## R01 动态请求与未定方法 URL 核对（27 + 9）

核对基线仍为构建 `202612020413` 的 760 个本地固化 JS（全部 14 个涉及文件 SHA-256 与 [hosted-ui.json](hosted-ui.json) 一致），并结合 REA 静态应用分析（`ev_3b62f490d85fffd15593775fa8d387e28b78cb38cae2cb90bdfe86a751a65166`，摘要视图 `ev_0467a4a1eda440a6192dc72088f7a19230a70b54d163ea9f2b723722777dc79a`）及语义前向追踪（`ev_926d75d5752b33e00858211b57b1bb12bcb91a7ffb9ad95e721fbd5eea08a54b`、`ev_99fde072316309474a9f286d266c21bcca4164bebdacfd8c80b3bff1ee8c99cc`；详见 [rea-evidence.json](rea-evidence.json)）。

- **汇总口径（共 36 项）**：已确认 **29 项**，仍待核 **7 项**；本轮结论全部为**静态推导**（0 项运行时观察）。
  - **27 处 URL 未定值请求**：已确认 **20 处**（其中具体业务路径/模板 **14 处**、非业务/框架内部结构 **6 处**），仍待核 **7 处**（均为用户运行时配置的第三方动态代理提取/刷新链接，经 `window.bitClientMain.proxyRequest` 发起 `GET`）。
  - **9 处 HTTP 方法未知的 URL 属性**：已确认 **9 处**（全部为 `POST`），仍待核 **0 处**。
- **连带修正**：上表 `DZuyjqGi.js @3934`（`PUT /complete`）与 `@4015`（`PUT /restore`）同样由静态前缀表 `o[type]` 拼出，实际对应 `/v1/todos/browser`、`/v1/cloudphone/todos`、`/v1/cloudphone/ios/todos`、`/v1/cloudcomputer/todos` 四个前缀下的 `/complete` 与 `/restore`。

### 一、27 处 URL 未定值请求（U01–U27）

| 编号 | 状态 | 触发页面 / 来源 | 方法 | 路径模板 | 证据位置 | 依据 | 无法确认原因 / 备注 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| U01 | 已确认（非请求） | 无（内嵌 Axios 内部配置合并） | 无（非请求） | 无（非请求） | `Jo3xCB2x.js [54166,54619)` | 静态推导 | Axios `mergeConfig` 策略映射表 `s={url:i,method:i,...}`，并非发起请求 |
| U02 | 已确认（框架工厂） | 无（内嵌 Axios 原型工厂） | `DELETE`/`GET`/`HEAD`/`OPTIONS` | 无独立业务路径 | `Jo3xCB2x.js [66565,66599)` | 静态推导 | `Axios.prototype[method]` 通用包装工厂，路径由各业务调用点传入 |
| U03 | 已确认（框架工厂） | 无（内嵌 Axios 原型工厂） | `POST`/`PUT`/`PATCH` | 无独立业务路径 | `Jo3xCB2x.js [66717,66792)` | 静态推导 | `Axios.prototype[method]` 及 `*Form` 通用包装工厂 |
| U04 | 已确认（包装器闭合） | `../pages/authorized-login.vue`（`Ap1ar-pX.js`）、`../pages/profile/index.vue`（`By1kgiix.js`）、`../pages/profile/addPasswordDialog.vue`（`Dmex33FH.js`） | `POST` | `/third/bind/email`、`/third/unbind`、`/third/update/password` | `Jo3xCB2x.js [198412,198469)`（`hs` 定义 `[198381,198471)`；调用 `@198899`/`@199051`/`@199128`） | 静态推导 | 内部加密 POST 包装器 `hs`（未导出，`X-Auth-Type: X1`），全部 3 处调用点已闭合，见下附表 |
| U05 | 已确认 | `../pages/environment/index.vue`（`JhQ8DkdQ.js` 导入 `eI`→`Os`） | `DELETE` | `/v1/cloudphone/cloudPhonesEvn ` | `Jo3xCB2x.js [200145,200206)`（`Os` `@200129`，导出 `eI` `@738808`） | 静态推导 | 字面量路径末尾多 1 个尾随空格导致初筛归入未定值 |
| U06 | 已确认（非请求） | 无（Axios 缓存键生成函数 `Jh`） | 无（非请求） | 无（非请求） | `Jo3xCB2x.js [328414,328441)`（`Jh` `[328308,328444)`；调用 `@326794`/`@328955`） | 静态推导 | 计算缓存哈希 `Yi(JSON.stringify({method,url,data}))`，不发 HTTP 请求 |
| U07 | 已确认（包装器闭合） | 根组件 `App`、`login.vue`、`register.vue`、`resetPassForm.vue`、`forgetAccount.vue`、`authorized-login.vue`、`TwoFaValidation.vue`、`profile/*`（共 12 个页面/入口） | `POST` | 共 22 个字面量路径（`/users/*` 19 个、`/v1/*` 3 个，含 P01–P03） | `Jo3xCB2x.js [329573,329630)`（`Zh` 定义 `[329542,329632)` 及 22 处调用偏移） | 静态推导 | 内部加密 POST 包装器 `Zh`（未导出，`X-Auth-Type: X1`），全部 22 处调用点已闭合，见下附表 |
| U08 | 已确认（框架定义） | 无（Quasar `QUploader` props） | 默认 `POST` | 无独立业务路径 | `Jo3xCB2x.js [703043,703327)` | 静态推导 | `QUploader` props 声明 `method.default="POST"`，支撑 P04–P09 方法确认 |
| U09 | 已确认（框架定义） | 无（Quasar `QUploader` 插件） | 由 `method` prop 决定（默认 `POST`） | 无独立业务路径 | `Jo3xCB2x.js [703472,703661)`、`[705308,705331)` | 静态推导 | `QUploader` `injectPlugin` 属性封装，随后以 `s.open(u("method",e),c)` 发 XHR |
| U10 | 仍待核 | `../pages/browser/ExtractIpProgress.vue`（`6YGS7wjg.js` `show()`；挂载于 `browser/index.vue`、`BatchOpenProgress.vue`） | `GET` | `<dynamic:config.dynamicIpUrl>` | `6YGS7wjg.js [1918,1960)`；`electron-main.js [505719,506038)` | 静态推导 | 经 IPC `proxy-request` 请求用户配置的第三方提取 IP 链接 `config.dynamicIpUrl`，域名与路径随用户代理配置变化，静态不可定值 |
| U11 | 仍待核 | `../pages/browser/ExtractIpProgress.vue`（`6YGS7wjg.js` `duplicateCheckAndRetry()`） | `GET` | `<dynamic:config.dynamicIpUrl>` | `6YGS7wjg.js [3089,3154)`；`electron-main.js [505719,506038)` | 静态推导 | 同 U10；开启查重且 IP 重复时最多重试 5 次请求 `this.config.dynamicIpUrl`，静态不可定值 |
| U12 | 已确认 | `../pages/browser/ExtractIpProgress.vue`（`6YGS7wjg.js` `rolaWhitelist()`；`dynamicIpChannel==="rola"` 且需加白名单） | `GET` | `http://api.rola-ip.co/user_add_whitelist?token={userInfo.rolaIpToken}&ip={ip}` | `6YGS7wjg.js [5892,5996)`；`electron-main.js [505719,506038)` | 静态推导 | 第三方 Rola 动态代理加白名单接口，经 IPC `proxy-request` 发出 |
| U13 | 仍待核 | `../pages/browser/ExtractIpProgress.vue`（`6YGS7wjg.js` `rolaWhitelist()` 加白后重试） | `GET` | `<dynamic:config.dynamicIpUrl>` | `6YGS7wjg.js [6096,6161)`；`electron-main.js [505719,506038)` | 静态推导 | 同 U10；Rola 加白成功后重拉用户配置的 `this.config.dynamicIpUrl`，具体主机与参数取决于用户配置 |
| U14 | 仍待核 | `../pages/browser/ExtractIpProgress.vue`（`6YGS7wjg.js` `extractWithoutMsg()`；由 `BatchOpenProgress.vue` `D9SeB6mG.js @3009` 批量开窗调用） | `GET` | `<dynamic:config.dynamicIpUrl>` | `6YGS7wjg.js [6461,6503)`；`D9SeB6mG.js @3009`；`electron-main.js [505719,506038)` | 静态推导 | 同 U10；`proxyMethod===3` 时静默请求用户配置的 `t.dynamicIpUrl`，静态不可定值 |
| U15 | 已确认 | 共享字典服务 `CWlilJmQ.js`（导出 `g`→`a()`；被 `CorrectChannel.vue`、`browser/SearchFilter.vue`、`cost/recharge*.vue` 及 `CznKKeOW.js`/`DAk7p2wn.js` 等 40+ 页调用） | `POST` | `/v1/sysDictionarys/getChildrenListByNames` | `CWlilJmQ.js [569,668)`（常量 `i` `[358,410)`）；REA `ev_926d75d5752b33e00858211b57b1bb12bcb91a7ffb9ad95e721fbd5eea08a54b` | 静态推导 | 同模块常量 `i` 传播（单字典 24h 缓存查询） |
| U16 | 已确认 | 共享字典服务 `CWlilJmQ.js`（导出 `g`→`u()`，同 U15 调用面） | `POST` | `/v1/sysDictionarys/getChildrenListByNames` | `CWlilJmQ.js [756,808)`（常量 `i` `[358,410)`）；REA `ev_926d75d5752b33e00858211b57b1bb12bcb91a7ffb9ad95e721fbd5eea08a54b` | 静态推导 | 同模块常量 `i` 传播（批量 24h 缓存查询） |
| U17 | 已确认 | 共享字典服务 `CWlilJmQ.js`（导出 `g`→`l()`，同 U15 调用面） | `POST` | `/v1/sysDictionarys/getChildrenListByNames` | `CWlilJmQ.js [880,919)`（常量 `i` `[358,410)`）；REA `ev_926d75d5752b33e00858211b57b1bb12bcb91a7ffb9ad95e721fbd5eea08a54b` | 静态推导 | 同模块常量 `i` 传播（批量无缓存查询） |
| U18 | 已确认 | 共享字典服务 `CWlilJmQ.js`（导出 `g`→`f()`，同 U15 调用面） | `POST` | `/v1/sysDictionarys/getChildrenListByNames` | `CWlilJmQ.js [944,990)`（常量 `i` `[358,410)`）；REA `ev_926d75d5752b33e00858211b57b1bb12bcb91a7ffb9ad95e721fbd5eea08a54b` | 静态推导 | 同模块常量 `i` 传播（单字典无缓存查询） |
| U19 | 仍待核 | `../pages/browser/ProxyUpdate.vue`（`CHM0Em4D.js @17192`）、`../pages/browser/index.vue`（`Dn6qVVrD.js @42451`）、`../pages/agentIp/batchUpdateDisposition.vue`（`CXcodEMd.js @6798`） | `GET` | `<dynamic:refreshProxyUrl>` | `DNjeG7Wx.js [243,263)`；`Jo3xCB2x.js @91181`（`cT` 校验）；`electron-main.js [505719,506038)` | 静态推导 | 经 `http(s)://` 正则校验后通过 IPC `proxy-request` 请求用户配置的代理刷新链接 `refreshProxyUrl`，域名与路径随用户配置变化，静态不可定值 |
| U20 | 仍待核 | `../pages/browser/ProxyUpdate.vue`（`CHM0Em4D.js` `extract()`；被 `updateBrowser.vue`、`ProxyUpdateWrap.vue`、`updateProxy.vue`、`setting/basePage.vue` 等复用） | `GET` | `<dynamic:extractForm.dynamicIpUrl>` | `CHM0Em4D.js [2870,2940)`；`electron-main.js [505719,506038)` | 静态推导 | 用户在代理配置表单输入并点击测试的第三方提取链接 `extractForm.dynamicIpUrl`，经 IPC `proxy-request` 发出，静态不可定值 |
| U21 | 已确认 | `../pages/extensions/index.vue`（`IAs2f0D_.js` `detect()` `@12360`、`handleUpdateChrome()` `@11264`） | `GET` | `https://chrome-stats.com/api/detail?id={extensionId}` | `IAs2f0D_.js [12848,13010)`；`electron-main.js [505719,506038)` | 静态推导 | 经 IPC `proxy-request` 请求第三方 `chrome-stats.com` 获取扩展元信息（含硬编码 `x-api-key`） |
| U22 | 已确认 | `../pages/extensions/index.vue`（`IAs2f0D_.js` `detect()` `@12360` → `getGoogleExtensionInfo` 失败回退） | `GET` | `https://chromewebstore.google.com/detail/{…}` | `IAs2f0D_.js [13107,13174)`；`IAs2f0D_.js @4477`（前缀校验规则）；`electron-main.js [505719,506038)` | 静态推导 | 仅 `detect()` 传入非空 URL，`rules.chromeWebStore` 强制要求以 `https://chromewebstore.google.com/detail/` 开头并含 32 位扩展 ID；具体扩展路径段由用户输入 |
| U23 | 已确认 | `../pages/browser/index.vue`、`../pages/environment/index.vue`、`../pages/environment/iosIndex.vue`、`../pages/cloudComputer/index.vue`（经 `51CedE7j.js` 调用 `fetchTodoList`） | `POST` | `/v1/todos/todoList`、`/v1/cloudphone/todos/todoList`、`/v1/cloudphone/ios/todos/todoList`、`/v1/cloudcomputer/todos/todoList` | `DZuyjqGi.js [2675,2710)`（静态表 `[35,413)`）；`51CedE7j.js`；REA `ev_99fde072316309474a9f286d266c21bcca4164bebdacfd8c80b3bff1ee8c99cc` | 静态推导 | 按 `type`（`browser`/`android`/`apple`/`cloudComputer`）静态查表 `r[type]` |
| U24 | 已确认 | 同 U23（四类列表页经 `51CedE7j.js` 调用 `createTodo`） | `POST` | `/v1/todos/browser`、`/v1/cloudphone/todos`、`/v1/cloudphone/ios/todos`、`/v1/cloudcomputer/todos` | `DZuyjqGi.js [3239,3270)`（静态表 `[35,413)`）；REA `ev_99fde072316309474a9f286d266c21bcca4164bebdacfd8c80b3bff1ee8c99cc` | 静态推导 | 按 `type` 静态查表 `o[type]` |
| U25 | 已确认 | 同 U23（四类列表页经 `51CedE7j.js` 调用 `updateTodo`） | `PUT` | `/v1/todos/browser`、`/v1/cloudphone/todos`、`/v1/cloudphone/ios/todos`、`/v1/cloudcomputer/todos` | `DZuyjqGi.js [3667,3697)`（静态表 `[35,413)`）；REA `ev_99fde072316309474a9f286d266c21bcca4164bebdacfd8c80b3bff1ee8c99cc` | 静态推导 | 按 `type` 静态查表 `o[type]` |
| U26 | 已确认 | 同 U23（四类列表页经 `51CedE7j.js` 调用 `deleteTodo`） | `DELETE` | `/v1/todos/browser`、`/v1/cloudphone/todos`、`/v1/cloudphone/ios/todos`、`/v1/cloudcomputer/todos` | `DZuyjqGi.js [4341,4379)`（静态表 `[35,413)`）；REA `ev_99fde072316309474a9f286d266c21bcca4164bebdacfd8c80b3bff1ee8c99cc` | 静态推导 | 按 `type` 静态查表 `o[type]` |
| U27 | 仍待核 | `../pages/agentIp/batchExtractIp.vue`（`B2AoJVML.js` `extract()`；挂载于 `agentIp/management.vue`、`agentIp/index.vue`、`batchUpdateDisposition.vue`） | `GET` | `<dynamic:extractForm.dynamicIpUrl>` | `B2AoJVML.js [2274,2322)`；`electron-main.js [505719,506038)` | 静态推导 | 用户在批量提取代理弹窗输入的第三方提取链接 `extractForm.dynamicIpUrl`，经 IPC `proxy-request` 发出，静态不可定值 |

#### 附表：U04（`hs`）与 U07（`Zh`）闭合展开的 25 处加密 POST 接口（`X-Auth-Type: X1`）

`hs` 与 `Zh` 均未从 `Jo3xCB2x.js` 导出，二者体结构完全一致（`Hh({url:e,method:"post",data:t,headers:{"X-Auth-Type":"X1"}})`）。初筛未解析这 2 处包装器，导致以下 25 处调用中 22 处此前未出现在候选表、3 处仅出现在未定方法属性表（P01–P03）。全部为静态推导：

| 包装器 | 方法 | 路径 | 触发页面 / 入口 | 证据位置（`Jo3xCB2x.js`） |
| --- | --- | --- | --- | --- |
| `hs` | `POST` | `/third/bind/email` | `../pages/authorized-login.vue`（`Ap1ar-pX.js`，导入 `W`） | `[198899,198957)` |
| `hs` | `POST` | `/third/unbind` | `../pages/profile/index.vue`（`By1kgiix.js`，导入 `fx`） | `[199051,199105)` |
| `hs` | `POST` | `/third/update/password` | `../pages/profile/addPasswordDialog.vue`（`Dmex33FH.js`，导入 `fe`） | `[199128,199191)` |
| `Zh` | `POST` | `/users/mailLoginV2` | `../pages/login.vue`（经 Vuex `user/login`） | `[208242,208301)` |
| `Zh` | `POST` | `/users/loginV2` | `../pages/login.vue`（经 Vuex `user/login`） | `[208358,208393)` |
| `Zh` | `POST` | `/users/getRestrictionStatusV2` | `../pages/login.vue`（`B311CQIM.js`，导入 `k`） | `[329654,329724)` |
| `Zh` | `POST` | `/users/registerV2` | `../pages/register.vue`（`Bp01yCBG.js`，导入 `K`） | `[329753,329811)` |
| `Zh` | `POST` | `/users/sendSmsForRegister` | `../pages/register.vue`（`Bp01yCBG.js`，导入 `I`） | `[329834,329900)` |
| `Zh` | `POST` | `/users/virtualPhone` | `../pages/register.vue`（`Bp01yCBG.js`，导入 `J`） | `[329923,329983)` |
| `Zh` | `POST` | `/users/modifyPwd` | `../pages/resetPass/resetPassForm.vue`（`DofPRQz-.js`，导入 `aN`） | `[330012,330069)` |
| `Zh` | `POST` | `/users/personalCenterPwd` | `../pages/resetPass/resetPassForm.vue`（`DofPRQz-.js`，导入 `aL`） | `[330098,330163)` |
| `Zh` | `POST` | `/users/sendSmsForResetPwdV2` | `../pages/resetPass/resetPassForm.vue`（`DofPRQz-.js`，导入 `aK`） | `[330186,330254)` |
| `Zh` | `POST` | `/users/checkEmailV2` | `../pages/profile/emailDialog.vue`（`B4KHq4O8.js`，导入 `e3`） | `[331139,331204)` |
| `Zh` | `POST` | `/users/bindEmail` | `../pages/profile/emailDialog.vue`（`B4KHq4O8.js`，导入 `e4`） | `[331230,331287)` |
| `Zh` | `POST` | `/users/resetPwd` | `../pages/profile/passwordForm.vue`（`Bz_QO0Yb.js`，导入 `fK`） | `[331310,331366)` |
| `Zh` | `POST` | `/users/modifyPhone` | `../pages/profile/telDialog.vue`（`YLg9TKRT.js`，导入 `fJ`） | `[331389,331448)` |
| `Zh` | `POST` | `/users/sendSmsModfyPhoneV2` | `../pages/profile/telDialog.vue`（`YLg9TKRT.js`，导入 `fH`） | `[331471,331538)` |
| `Zh` | `POST` | `/users/checkPhoneV2` | `../pages/profile/telDialog.vue`（`YLg9TKRT.js`，导入 `fI`） | `[331561,331626)` |
| `Zh` | `POST` | `/users/getUserNameByPhone` | `../pages/forgetAccount.vue`（`By1iNnal.js`，导入 `U`） | `[331806,331872)` |
| `Zh` | `POST` | `/users/sendSmsForUsernameV2` | `../pages/forgetAccount.vue`（`By1iNnal.js`，导入 `T`） | `[331977,332045)` |
| `Zh` | `POST` | `/v1/sysUsers/sendSmsSecondAuthV2` | `../pages/profile/twoFA.vue`（`l7NR2Mrp.js`，导入 `fF`；同 P01） | `[333112,333185)` |
| `Zh` | `POST` | `/v1/sysUsers/loginSecondAuthBySmsV2` | `../pages/TwoFaValidation.vue`（`BZjM_7Xu.js`，导入 `aH`；同 P02） | `[333208,333284)` |
| `Zh` | `POST` | `/users/getCodeFromEMailV3` | `login.vue`、`register.vue`、`authorized-login.vue`、`TwoFaValidation.vue`、`profile/twoFA.vue`、`profile/emailDialog.vue`（导入 `u`） | `[333328,333394)` |
| `Zh` | `POST` | `/users/logOff` | `../pages/profile/index.vue`（`By1kgiix.js`，导入 `fB`） | `[335509,335563)` |
| `Zh` | `POST` | `/v1/apis/setFingerPrintData` | 根组件 `App`（`Jo3xCB2x.js @469246` `mounted()`→`ky()`；同 P03） | `[432677,432745)` |

### 二、9 处 HTTP 方法未知的 URL 属性（P01–P09）

| 编号 | 状态 | 触发页面 | 方法 | 路径模板 | 证据位置 | 依据 |
| --- | --- | --- | --- | --- | --- | --- |
| P01 | 已确认 | `../pages/profile/twoFA.vue`（`l7NR2Mrp.js` 导入 `fF`→`Fv`） | `POST` | `/v1/sysUsers/sendSmsSecondAuthV2` | `Jo3xCB2x.js [333115,333184)`；`Zh` `[329542,329632)`；导出 `fF` `@739365` | 静态推导 |
| P02 | 已确认 | `../pages/TwoFaValidation.vue`（`BZjM_7Xu.js` 导入 `aH`→`jv`） | `POST` | `/v1/sysUsers/loginSecondAuthBySmsV2` | `Jo3xCB2x.js [333211,333283)`；`Zh` `[329542,329632)`；导出 `aH` `@736472` | 静态推导 |
| P03 | 已确认 | 根组件 `App`（`Jo3xCB2x.js @469246` `mounted()`→`ky()`，7 天 Cookie 节流） | `POST` | `/v1/apis/setFingerPrintData` | `Jo3xCB2x.js [432680,432744)`；`ky` `@431066`；`Zh` `[329542,329632)`；`@469246` | 静态推导 |
| P04 | 已确认 | `../pages/environment/updatePhone.vue`（`BHPjEmz0.js`，挂载于云手机列表页） | `POST` | `${BASE_URL}/v1/cloudphone/cloudPhonesEvn/importData` | `BHPjEmz0.js [26216,26478)`；`Bcd7nXjC.js @1388`（`ExcelUploader`→`q-uploader`）；`Jo3xCB2x.js [703043,703327)`、`[705308,705331)` | 静态推导 |
| P05 | 已确认 | `../pages/environment/batchUpdatePhone.vue`（`CKbUZCSe.js`，挂载于云手机列表页） | `POST` | `${BASE_URL}/v1/cloudphone/cloudPhonesEvn/batchUpdate` | `CKbUZCSe.js [1305,1499)`；`Bcd7nXjC.js @1388`；`Jo3xCB2x.js [703043,703327)`、`[705308,705331)` | 静态推导 |
| P06 | 已确认 | `../pages/browser/importCookies.vue`（`Di9Nf7X6.js`，挂载于 `browser/index.vue`） | `POST` | `${BASE_URL}/v1/browserInfos/importCookieText` | `Di9Nf7X6.js [1219,1410)`；`Bcd7nXjC.js @1388`（`accept=".zip"`）；`Jo3xCB2x.js [703043,703327)`、`[705308,705331)` | 静态推导 |
| P07 | 已确认 | `../pages/browser/importBrowser.vue`（`BfbSbYar.js`，挂载于 `browser/index.vue`） | `POST` | `${BASE_URL}/v1/browserInfos/importData` | `BfbSbYar.js [10910,11168)`；`Bcd7nXjC.js @1388`；`Jo3xCB2x.js [703043,703327)`、`[705308,705331)` | 静态推导 |
| P08 | 已确认 | `../pages/browser/BatchUpdate.vue`（`B8u8b2tk.js`，挂载于 `browser/index.vue`） | `POST` | `${BASE_URL}/v1/browserInfos/batchUpdate` | `B8u8b2tk.js [1503,1787)`；`Bcd7nXjC.js @1388`；`Jo3xCB2x.js [703043,703327)`、`[705308,705331)` | 静态推导 |
| P09 | 已确认 | `../pages/agentIp/batchUpdateAgent.vue`（`DkrNx1b9.js`，挂载于 `agentIp/management.vue`、`agentIp/index.vue`） | `POST` | `${BASE_URL}/v1/proxymanage/importProxyExcl` | `DkrNx1b9.js [2361,2649)`；`Bcd7nXjC.js @1388`；`Jo3xCB2x.js [703043,703327)`、`[705308,705331)` | 静态推导 |
