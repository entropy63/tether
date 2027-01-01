; Offer to take the phone link's firewall rule away too. Tether adds it only when
; asked, and removing it needs Windows' permission, so a silent or passive uninstall
; leaves it and never asks anything. netsh's words differ between languages; its exit
; code (0: the rule exists) does not.
!macro TETHER_OFFER_FIREWALL_REMOVAL
  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode <> 1
    Push $0
    Push $1
    nsExec::ExecToStack '"$SYSDIR\netsh.exe" advfirewall firewall show rule name="Tether phone link"'
    Pop $0
    Pop $1
    ${If} $0 == "0"
      ; "No" is the default: someone updating by hand also passes here.
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also remove the Windows Firewall rule that let your phone reach Tether? Answer No if you are updating. Windows will ask for your permission." /SD IDNO IDNO +2
      ExecShell "runas" "$SYSDIR\netsh.exe" 'advfirewall firewall delete rule name=all program="$INSTDIR\tether.exe"' SW_HIDE
    ${EndIf}
    Pop $1
    Pop $0
  ${EndIf}
!macroend

; The camera part was put in place with administrator rights, so taking it away needs them too.
; Never asked in a silent or passive uninstall: then a file and a registry key stay, but no camera.
; The key is tether_control::camera_files::KEY; ci/build-pc.sh compares the two.
!macro TETHER_OFFER_CAMERA_REMOVAL
  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode <> 1
    Push $0
    ; The uninstaller is a 32-bit program; the key is in the 64-bit part.
    SetRegView 64
    ReadRegStr $0 HKLM "Software\Classes\CLSID\{A6443FA2-0E27-40CA-82F3-B7F3EFAA21A5}\InprocServer32" ""
    SetRegView lastused
    ${If} $0 != ""
      ; "No" is the default: someone updating by hand also passes here.
      MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also remove the camera part that let apps on this PC use your phone's camera? Answer No if you are updating. Windows may ask for your permission." /SD IDNO IDNO +2
      ExecWait '"$INSTDIR\tether.exe" --remove-camera'
    ${EndIf}
    Pop $0
  ${EndIf}
!macroend

; The uninstaller's page says what stays. The box under it (worded in nsis/English.nsh,
; a copy of Tauri's own file with that one line changed) removes it: everything Tether
; keeps is under the two app.tether.pc folders. Files received from the phone are in
; Downloads and are the person's own, so they stay either way.
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Tether will be removed from the folder below. Your clipboard history, saved items, settings and paired phones stay on this PC unless you tick the box."

; Uninstalling must give Win+V back to Windows. Runs while the program is still there.
; Tether only removes what it added itself; it takes effect at the next sign-in.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\tether.exe" --undo-winv'
    ; Sizes that Tether added to the graphics driver's list for a phone go too. It ends at
    ; once if there are none, and in any case within five seconds.
    ExecWait '"$INSTDIR\tether.exe" --forget-shapes'
    !insertmacro TETHER_OFFER_FIREWALL_REMOVAL
    !insertmacro TETHER_OFFER_CAMERA_REMOVAL
  ${EndIf}
!macroend

; Uninstalling must not leave a "start with Windows" entry behind.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Tether"
    ; Tether's own key, where it notes that it took over Win+V. Turning that off
    ; empties the key but leaves it. With the box ticked it goes; a note still in it
    ; means Win+V was not given back, and then it stays.
    ${If} $DeleteAppDataCheckboxState = 1
      DeleteRegKey /ifnovalues HKCU "Software\app.tether.pc"
    ${EndIf}
  ${EndIf}
!macroend
