; The recorder lives in the tray, so it must be closed before its files are replaced.
!macro NSIS_HOOK_PREINSTALL
  nsExec::Exec 'taskkill /F /IM clutch.exe'
  Pop $0
  Sleep 500
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::Exec 'taskkill /F /IM clutch.exe'
  Pop $0
  Sleep 500
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Clutch"
  ${EndIf}
!macroend
