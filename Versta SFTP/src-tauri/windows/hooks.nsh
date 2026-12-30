; Moves an existing Electron install (0.1.x) out of the way before this build is
; installed. Its uninstaller keeps %APPDATA%\sftp-client, where servers, keys and
; settings are stored. It runs before
; this installer creates its shortcuts, so the old ones it removes are replaced.
!define OLD_ELECTRON_DIR "$LOCALAPPDATA\Programs\versta"
; electron-builder derives this key from the appId com.example.sftpclient.
!define OLD_ELECTRON_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\13d6efa7-7d65-5806-96c2-eb55b7a47cad"
!define OLD_TAURI_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Versta"

!macro NSIS_HOOK_PREINSTALL
  ; Tauri keys NSIS installs by product name. Run the previous uninstaller in
  ; silent mode so it removes the Versta shortcuts while keeping the profile.
  ReadRegStr $0 HKCU "${OLD_TAURI_KEY}" "InstallLocation"
  ${If} $0 != ""
    StrCpy $1 $0 1
    ${If} $1 == '$\"'
      StrCpy $0 $0 -1 1
    ${EndIf}
    ${If} ${FileExists} "$0\uninstall.exe"
      ClearErrors
      ExecWait '"$0\uninstall.exe" /S _?=$0' $1
      ${If} ${Errors}
      ${OrIf} $1 != 0
        Abort "Could not remove the previous Versta installation. Close Versta and run the installer again."
      ${EndIf}
      Delete "$0\uninstall.exe"
      RMDir "$0"
    ${EndIf}
  ${EndIf}

  IfFileExists "${OLD_ELECTRON_DIR}\Uninstall Versta.exe" 0 +2
    ExecWait '"${OLD_ELECTRON_DIR}\Uninstall Versta.exe" /currentuser /S _?=${OLD_ELECTRON_DIR}'
  IfFileExists "${OLD_ELECTRON_DIR}\*.*" 0 +2
    RMDir /r "${OLD_ELECTRON_DIR}"
  DeleteRegKey HKCU "${OLD_ELECTRON_KEY}"
  SetOutPath "$INSTDIR"
!macroend

; electron-updater starts the new installer with --force-run when the app should
; open again afterwards.
!macro NSIS_HOOK_POSTINSTALL
  ClearErrors
  ${GetOptions} $CMDLINE "--force-run" $0
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\${MAINBINARYNAME}.exe"'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Keep the profile and reset the wizard only after uninstalling the app.
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$APPDATA\sftp-client\config.json"
    ClearErrors
    FileOpen $0 "$APPDATA\sftp-client\setup-reset" w
    ${IfNot} ${Errors}
      FileClose $0
    ${EndIf}
  ${EndIf}
!macroend
