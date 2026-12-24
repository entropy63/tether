; Uninstalling must give Win+V back to Windows. Runs while the program is still there.
; Tether only removes what it added itself; it takes effect at the next sign-in.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\tether.exe" --undo-winv'
  ${EndIf}
!macroend

; Uninstalling must not leave a "start with Windows" entry behind.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Tether"
  ${EndIf}
!macroend
