!macro NSIS_HOOK_PREUNINSTALL
  ; put the taskbar, icons and windows back before the program goes away
  ExecWait '"$INSTDIR\freeframe.exe" --restore'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Freeframe"
    ReadEnvStr $R0 USERNAME
    nsExec::Exec '"$SYSDIR\schtasks.exe" /delete /tn "Freeframe ($R0)" /f'
    Pop $R0
  ${EndIf}
!macroend
