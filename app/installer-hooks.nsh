; Uninstalling must not leave a "start with Windows" entry behind.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Tether"
  ${EndIf}
!macroend
