; Complète le désinstallateur de Tauri, qui retire déjà l'exécutable, les raccourcis et la clé Run.
; La case « supprimer les données » décide du sort des sessions et de la base. Tout le reste part
; dans tous les cas.

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Notifications\Settings\${BUNDLEID}"
    ; Traces que Windows garde sous notre nom.
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Search\JumplistData" "${BUNDLEID}"
    DeleteRegValue HKCU "Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "$INSTDIR\${MAINBINARYNAME}.exe.FriendlyAppName"
    DeleteRegValue HKCU "Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache" "$INSTDIR\${MAINBINARYNAME}.exe.ApplicationCompany"
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"

    ; WebView2 s'arrête quelques secondes après l'application et garde ses fichiers ouverts.
    SetShellVarContext current
    StrCpy $R0 0
    ${Do}
      RMDir /r "$LOCALAPPDATA\${BUNDLEID}\interface"
      RMDir /r "$LOCALAPPDATA\${BUNDLEID}\journaux"
      ${If} $DeleteAppDataCheckboxState = 1
        RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
      ${Else}
        RMDir "$LOCALAPPDATA\${BUNDLEID}"
      ${EndIf}
      ${IfNot} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\interface\*.*"
      ${AndIfNot} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\journaux\*.*"
        ${ExitDo}
      ${EndIf}
      IntOp $R0 $R0 + 1
      Sleep 500
    ${LoopUntil} $R0 >= 20
  ${EndIf}
!macroend
