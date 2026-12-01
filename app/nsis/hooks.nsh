; Pasos propios del instalador de Shibals. La plantilla NSIS de Tauri incluye este
; archivo e inserta cada macro en su lugar. $UpdateMode vale 1 cuando lo corre una
; actualización automática (/UPDATE): ahí no se toca lo que eligió el usuario.

; Después de instalar: arrancar con Windows, activado por defecto. Mismo valor que escribe y
; borra el agente desde la bandeja ("Arrancar con Windows"), con la ruta entre comillas.
!macro NSIS_HOOK_POSTINSTALL
  ${If} $UpdateMode <> 1
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Shibals" '"$INSTDIR\${MAINBINARYNAME}.exe"'
  ${EndIf}
!macroend

; Después de desinstalar: borrar %LOCALAPPDATA%\Shibals entero (el token de la PC cifrado con
; DPAPI y los logs). El valor de arranque con Windows ya lo borra la plantilla de Tauri.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    SetShellVarContext current
    RMDir /r "$LOCALAPPDATA\Shibals"
  ${EndIf}
!macroend
