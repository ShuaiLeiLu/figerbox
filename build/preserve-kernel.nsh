; Online upgrades keep the kernel from the registered installation. The old
; uninstaller removes its resources before the new app's files are extracted.
!macro copyKernel source destination
  nsExec::ExecToLog '"$SYSDIR\robocopy.exe" "${source}" "${destination}" /E /XJ /R:1 /W:1 /NFL /NDL /NP'
  Pop $0
  ${If} $0 == "error"
  ${OrIf} $0 == "timeout"
  ${OrIf} $0 >= 8
    MessageBox MB_OK|MB_ICONSTOP "无法保留已安装的 Chromium 内核。请检查磁盘空间，或使用含内核的完整安装包。" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
!macroend

!macro customHeader
  !ifndef BUILD_UNINSTALLER
    Section "-Preserve bundled kernel"
      ReadRegStr $1 SHELL_CONTEXT "${INSTALL_REGISTRY_KEY}" InstallLocation
      ${If} $1 != ""
      ${AndIf} ${FileExists} "$1\resources\runtime\chrome-bin\148\*.*"
        InitPluginsDir
        !insertmacro copyKernel "$1\resources\runtime\chrome-bin\148" "$PLUGINSDIR\kernel-148"
      ${EndIf}
    SectionEnd
  !endif
!macroend

!macro customInstall
  ${If} ${FileExists} "$PLUGINSDIR\kernel-148\*.*"
    !insertmacro copyKernel "$PLUGINSDIR\kernel-148" "$INSTDIR\resources\runtime\chrome-bin\148"
  ${EndIf}
!macroend
