; Completes Tauri's uninstaller, which already removes the program, the shortcuts and the Run key.
; The "delete the data" box decides for the sessions and the database. Everything else goes in all
; cases.

!include "${TAURIDIR}\installer\messages.nsh"

; Up to 0.1.9, the displayed name was "razzia". Windows does not tell the two apart: folder, keys and
; shortcuts are taken over, but an existing file keeps its old spelling, which the Start menu and the
; notifications show.
!macro RAZZIA_RENAME FOLDER
  ${If} ${FileExists} "${FOLDER}\${PRODUCTNAME}.lnk"
    Rename "${FOLDER}\${PRODUCTNAME}.lnk" "${FOLDER}\${PRODUCTNAME}-.lnk"
    Rename "${FOLDER}\${PRODUCTNAME}-.lnk" "${FOLDER}\${PRODUCTNAME}.lnk"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro RAZZIA_RENAME "$SMPROGRAMS"
  !insertmacro RAZZIA_RENAME "$DESKTOP"
  ; The uninstaller will speak the same language. Without this value, it would ask for it first.
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "Installer Language" $LANGUAGE
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\${BUNDLEID}"
    ; Traces that Windows keeps under our name.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Search\JumplistData" "${BUNDLEID}"
    DeleteRegValue HKCU "Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "$INSTDIR\${MAINBINARYNAME}.exe.FriendlyAppName"
    DeleteRegValue HKCU "Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "$INSTDIR\${MAINBINARYNAME}.exe.ApplicationCompany"
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"

    ; WebView2 stops a few seconds after the application and keeps its files open, cookies included. The
    ; loop only ends once everything that had to go is really gone, or after 20 s.
    SetShellVarContext current
    StrCpy $R0 0
    ${Do}
      StrCpy $R1 ""
      ${If} $DeleteAppDataCheckboxState = 1
        RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
        ${If} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\*.*"
          StrCpy $R1 "$LOCALAPPDATA\${BUNDLEID}"
        ${EndIf}
      ${Else}
        RMDir /r "$LOCALAPPDATA\${BUNDLEID}\interface"
        RMDir /r "$LOCALAPPDATA\${BUNDLEID}\logs"
        ; Name of the log folder up to 1.0.1.
        RMDir /r "$LOCALAPPDATA\${BUNDLEID}\journaux"
        ; Only if it is empty.
        RMDir "$LOCALAPPDATA\${BUNDLEID}"
        ${If} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\interface\*.*"
        ${OrIf} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\logs\*.*"
        ${OrIf} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\journaux\*.*"
          StrCpy $R1 "$LOCALAPPDATA\${BUNDLEID}"
        ${EndIf}
      ${EndIf}
      ${If} $R1 == ""
        ${ExitDo}
      ${EndIf}
      IntOp $R0 $R0 + 1
      Sleep 500
    ${LoopUntil} $R0 >= 40

    ${If} $R1 != ""
      SetErrorLevel 3
      DetailPrint "$(razziaNotErased)"
      ${If} $DeleteAppDataCheckboxState = 1
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(razziaDataLeft)" /SD IDOK
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(razziaFilesLeft)" /SD IDOK
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
