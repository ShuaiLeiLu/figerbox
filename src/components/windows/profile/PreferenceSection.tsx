import React from 'react';
import type { BrowserFingerPrint, BrowserProfile } from '../../../types';
import { SectionHeading, ToggleRow } from './parts';

interface PreferenceSectionProps {
  ordinary: boolean;
  form: Partial<BrowserProfile>;
  setForm: React.Dispatch<React.SetStateAction<Partial<BrowserProfile>>>;
  fp: BrowserFingerPrint;
  updateFp: (patch: Partial<BrowserFingerPrint>) => void;
}

export const PreferenceSection: React.FC<PreferenceSectionProps> = ({ ordinary, form, setForm, fp, updateFp }) => (
  <>
    <SectionHeading title="常用设置" />
    <div className="setting-grid">
      <ToggleRow
        label="网络故障停止打开"
        desc="代理或网络不可达时阻止启动"
        checked={!!form.stopWhileNetError}
        onChange={(v) => setForm({ ...form, stopWhileNetError: v })}
      />
      <ToggleRow
        label="IP发生变化停止打开"
        desc="当前出口 IP 与上次不一致时停止"
        checked={!!form.stopWhileIpChange}
        onChange={(v) => setForm({ ...form, stopWhileIpChange: v })}
      />
      <ToggleRow
        label="IP对应国家/地区变化停止打开"
        desc={ordinary ? '当前出口国家或地区与上次不一致时停止' : '出口国家变化时自动风控拦截'}
        checked={!!form.stopWhileCountryChange}
        onChange={(v) => setForm({ ...form, stopWhileCountryChange: v })}
      />
      <ToggleRow
        label="启动前删除缓存文件"
        desc="每次打开前清空临时缓存（保留扩展）"
        checked={!!form.clearCacheFilesBeforeLaunch}
        onChange={(v) => setForm({ ...form, clearCacheFilesBeforeLaunch: v })}
      />
      <ToggleRow
        label="禁止网页弹出消息通知"
        desc="屏蔽网站通知权限弹窗"
        checked={!!fp.disableNotifications}
        onChange={(v) => updateFp({ disableNotifications: v })}
      />
      <ToggleRow
        label="启动时静音"
        desc="默认静音该窗口所有标签页音频"
        checked={!!fp.muteAudio}
        onChange={(v) => updateFp({ muteAudio: v })}
      />
      <ToggleRow
        label="使用硬件加速模式"
        desc="开启 GPU 硬件加速提升渲染流畅度"
        checked={!fp.disableGpu}
        onChange={(v) => updateFp({ disableGpu: !v })}
      />
      {!ordinary && <ToggleRow
        label="忽略HTTPS证书错误"
        desc="自签名或异常证书页面直接打开"
        checked={!!fp.ignoreHttpsErrors}
        onChange={(v) => updateFp({ ignoreHttpsErrors: v })}
      />}
      <ToggleRow
        label="禁止加载图片"
        desc={ordinary ? '阻止网页加载图片' : '节省代理流量（0KB 表示屏蔽全部图片）'}
        checked={!!fp.abortImage && (!ordinary || (fp.abortImageMaxSize ?? 0) <= 0)}
        onChange={(v) => updateFp({ abortImage: v, abortImageMaxSize: ordinary ? 0 : v ? (fp.abortImageMaxSize ?? 0) : 10 })}
      />
      <ToggleRow
        label="禁止视频自动播放"
        desc={ordinary ? '与网页交互后才允许自动播放' : '禁止视频自动播放与预加载'}
        checked={!!fp.abortMedia}
        onChange={(v) => updateFp({ abortMedia: v })}
      />
      <ToggleRow
        label="禁止弹出谷歌翻译"
        desc="关闭浏览器自动弹出谷歌翻译浮窗"
        checked={!!fp.disableTranslatePopup}
        onChange={(v) => updateFp({ disableTranslatePopup: v })}
      />
      <ToggleRow
        label="禁止保存密码弹窗"
        desc="不再弹出浏览器保存密码提示框"
        checked={!!fp.credentialsEnableService}
        onChange={(v) => updateFp({ credentialsEnableService: v })}
      />
      <ToggleRow
        label="禁止网站读取剪贴板"
        desc="拦截网页默认读取剪贴板内容"
        checked={!!fp.disableClipboard}
        onChange={(v) => updateFp({ disableClipboard: v })}
      />
      <ToggleRow
        label="省内存模式"
        desc="自动释放闲置标签页内存占用"
        checked={!!fp.memorySaver}
        onChange={(v) => updateFp({ memorySaver: v })}
      />
      <ToggleRow
        label="启动前删除 Cookie"
        desc="每次打开窗口前自动清空本地 Cookie"
        checked={!!fp.clearCookiesBeforeLaunch}
        onChange={(v) => updateFp({ clearCookiesBeforeLaunch: v })}
      />
      <ToggleRow
        label="启动前删除历史记录"
        desc="每次打开窗口前自动清空浏览历史"
        checked={!!fp.clearHistoriesBeforeLaunch}
        onChange={(v) => updateFp({ clearHistoriesBeforeLaunch: v })}
      />
      {ordinary ? <>
        <ToggleRow
          label="禁止网站请求地理位置"
          desc="关闭后由浏览器询问是否允许网站访问位置"
          checked={fp.position === '2'}
          onChange={(v) => updateFp({ position: v ? '2' : '0' })}
        />
        <ToggleRow
          label="发送禁止跟踪请求"
          desc="随浏览请求向网站发送 Do Not Track 设置"
          checked={fp.doNotTrack === '1'}
          onChange={(v) => updateFp({ doNotTrack: v ? '1' : '0' })}
        />
      </> : <>
      <ToggleRow
        label="启动时随机指纹"
        desc="每次启动该窗口均重新随机生成指纹"
        checked={!!fp.randomFingerprintOnLaunch}
        onChange={(v) => updateFp({ randomFingerprintOnLaunch: v })}
      />
      <ToggleRow
        label="关闭后继续运行后台应用"
        desc="关闭浏览器后允许后台应用常驻"
        checked={!!fp.enableBackgroundMode}
        onChange={(v) => updateFp({ enableBackgroundMode: v })}
      />
      </>}
    </div>
  </>
);
