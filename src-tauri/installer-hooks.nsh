!macro NSIS_HOOK_PREUNINSTALL
  ; put the taskbar, icons and windows back before the program goes away
  ExecWait '"$INSTDIR\freeframe.exe" --restore'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Freeframe"
!macroend
