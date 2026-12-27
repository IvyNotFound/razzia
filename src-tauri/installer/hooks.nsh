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

    ; WebView2 s'arrête quelques secondes après l'application et garde ses fichiers ouverts, cookies
    ; compris. On ne sort que quand ce qui devait partir est vraiment parti, ou au bout de 20 s.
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
        RMDir /r "$LOCALAPPDATA\${BUNDLEID}\journaux"
        ; Seulement s'il est vide.
        RMDir "$LOCALAPPDATA\${BUNDLEID}"
        ${If} ${FileExists} "$LOCALAPPDATA\${BUNDLEID}\interface\*.*"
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
      DetailPrint "Données non effacées : $R1"
      ${If} $DeleteAppDataCheckboxState = 1
        MessageBox MB_OK|MB_ICONEXCLAMATION "razzia est désinstallé, mais une partie de vos données n'a pas pu être effacée. Des connexions à vos boutiques peuvent s'y trouver.$\r$\n$\r$\nRedémarrez le PC, puis supprimez ce dossier :$\r$\n$R1" /SD IDOK
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "razzia est désinstallé, mais des fichiers temporaires n'ont pas pu être effacés.$\r$\n$\r$\nRedémarrez le PC, puis supprimez les dossiers « interface » et « journaux » dans :$\r$\n$R1" /SD IDOK
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend
