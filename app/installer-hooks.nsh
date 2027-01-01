; While "administrator windows" or the processor's temperature is on, a second tether.exe runs with
; administrator rights. A setup without them may not end it, and Tauri's own check gives up as soon as
; there is one such. But it ends by itself once the ordinary Tether has: so that one is ended first, and
; the other is waited for. Nothing here asks for administrator rights, and where no such second one runs,
; nothing is done and Tauri's check does as always.

; 1: this setup has ended the ordinary Tether, and nothing new is there yet.
Var TetherClosed
; 1: on a page, where "Abort" only keeps the person there; else in the list of what the setup does.
Var TetherOnPage

; They stand here, and not above, because they need what Tauri's script brings along before this hook.
!macro NSIS_HOOK_PREFINISHPAGE
  !insertmacro TETHER_CLOSE_FUNCTIONS ""
  !insertmacro TETHER_CLOSE_FUNCTIONS "un."

  ; The installed version's own uninstaller runs after the next page, and it does not know how to wait.
  Function TetherLeaveWelcome
    StrCpy $TetherOnPage 1
    Call TetherClose
    StrCpy $TetherOnPage 0
  FunctionEnd
!macroend
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE TetherLeaveWelcome
; Cancelled after that: the old Tether goes on.
!define MUI_CUSTOMFUNCTION_ABORT TetherBack

!macro NSIS_HOOK_PREINSTALL
  Call TetherClose
!macroend

!macro NSIS_HOOK_POSTINSTALL
  StrCpy $TetherClosed 0
!macroend

!macro TETHER_CLOSE_FUNCTIONS UN
  ; Goes through every process of $INSTDIR's tether.exe. In $0: how many there are that this setup may
  ; not end. With $1 = 1 the others are ended, the way Tauri's check does it.
  Function ${UN}TetherLook
    Push $2
    Push $3
    Push $4
    Push $5
    Push $6
    Push $7
    Push $8
    Push $9
    StrCpy $9 0
    !insertmacro RestartManager_StartSession $2
    ${If} $2 != ""
      !insertmacro RestartManager_RegisterFile $2 "$INSTDIR\${MAINBINARYNAME}.exe"
      ${If} $0 = 0
        ; RM_PROCESS_INFO has 668 bytes and begins with an RM_UNIQUE_PROCESS. There are never 64.
        System::Alloc 42752
        Pop $3
        StrCpy $4 64
        System::Call 'RSTRTMGR::RmGetList(i r2, *i .r5, *i r4r4, p r3, *i .r5) i .r0'
        ${If} $0 = 0
        ${AndIf} $4 > 0
          ; A list of its own for those that are to end: the one above has all of them.
          !insertmacro RestartManager_StartSession $8
          StrCpy $7 0
          ${While} $4 > 0
            IntOp $4 $4 - 1
            IntOp $5 $4 * 668
            IntOp $5 $5 + $3
            System::Call '*$5(i .r6)'
            ; 1: PROCESS_TERMINATE
            System::Call 'kernel32::OpenProcess(i 1, i 0, i r6) p .r6'
            ${If} $6 = 0
              IntOp $9 $9 + 1
            ${Else}
              System::Call 'kernel32::CloseHandle(p r6)'
              System::Call 'RSTRTMGR::RmRegisterResources(i r8, i 0, p 0, i 1, p r5, i 0, p 0) i .r0'
              IntOp $7 $7 + 1
            ${EndIf}
          ${EndWhile}
          ${If} $1 = 1
          ${AndIf} $7 > 0
          ${AndIf} $8 != ""
            System::Call 'RSTRTMGR::RmShutdown(i r8, i ${RmForceShutdown}, p 0) i .r0'
            ${If} $0 = 0
              StrCpy $TetherClosed 1
            ${EndIf}
          ${EndIf}
          ${If} $8 != ""
            !insertmacro RestartManager_EndSession $8
          ${EndIf}
        ${EndIf}
        System::Free $3
      ${EndIf}
      !insertmacro RestartManager_EndSession $2
    ${EndIf}
    StrCpy $0 $9
    Pop $9
    Pop $8
    Pop $7
    Pop $6
    Pop $5
    Pop $4
    Pop $3
    Pop $2
  FunctionEnd

  ; Started again as it starts with Windows: without a window.
  Function ${UN}TetherBack
    ${If} $TetherClosed = 1
    ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--autostart"
    ${EndIf}
    StrCpy $TetherClosed 0
  FunctionEnd

  Function ${UN}TetherClose
    Push $0
    Push $1
    Push $2
    StrCpy $1 0
    Call ${UN}TetherLook
    ${If} $0 > 0
      ${IfNot} ${Silent}
      ${AndIf} $PassiveMode <> 1
        ; Tauri's own words. Its check finds nothing to ask about afterwards.
        nsis_tauri_utils::StrReplace "$(appRunningOkKill)" "{{product_name}}" "${PRODUCTNAME}"
        Pop $2
        ${If} ${Cmd} `MessageBox MB_OKCANCEL "$2" IDCANCEL`
          nsis_tauri_utils::StrReplace "$(appRunning)" "{{product_name}}" "${PRODUCTNAME}"
          Pop $2
          ${If} $TetherOnPage = 1
            Abort
          ${EndIf}
          Abort "$2"
        ${EndIf}
      ${EndIf}
      DetailPrint "Closing ${PRODUCTNAME}..."
      StrCpy $1 1
      Call ${UN}TetherLook
      StrCpy $1 0
      ; Up to 15 seconds.
      ${For} $2 1 30
        ${If} $0 = 0
          ${ExitFor}
        ${EndIf}
        Sleep 500
        Call ${UN}TetherLook
      ${Next}
      ${If} $0 > 0
        Call ${UN}TetherBack
        StrCpy $2 "${PRODUCTNAME} could not be closed. Choose Quit in ${PRODUCTNAME}'s menu near the clock, then start this again. If that does not help, restart the PC first."
        ${If} ${Silent}
          !insertmacro WriteErrorToConsole "$2$\n"
        ${Else}
          ; A box, as the page has only one short line. The setup waits there anyway.
          MessageBox MB_OK|MB_ICONEXCLAMATION "$2"
        ${EndIf}
        ${If} $TetherOnPage = 1
          Abort
        ${EndIf}
        Abort "${PRODUCTNAME} could not be closed."
      ${EndIf}
    ${EndIf}
    Pop $2
    Pop $1
    Pop $0
  FunctionEnd
!macroend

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
  Call un.TetherClose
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
