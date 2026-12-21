; Опция установщика: предложить автозапуск UTILHELP вместе с Windows.
; В тихом режиме (/S) вопрос не задаётся, существующая настройка не меняется.
!macro NSIS_HOOK_POSTINSTALL
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "UTILHELP"
  StrCmp $0 "" 0 utilhelp_autostart_done
  IfSilent utilhelp_autostart_done
  StrCmp $UpdateMode 1 utilhelp_autostart_done
  MessageBox MB_YESNO|MB_ICONQUESTION "Launch UTILHELP automatically when Windows starts?" IDNO utilhelp_autostart_done
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "UTILHELP" '"$INSTDIR\utilhelp.exe" --minimized'
  utilhelp_autostart_done:
!macroend

; Удаляем запись автозапуска при удалении приложения.
; Во время обновления ($UpdateMode = 1) запись сохраняется.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "UTILHELP"
  ${EndIf}
!macroend
