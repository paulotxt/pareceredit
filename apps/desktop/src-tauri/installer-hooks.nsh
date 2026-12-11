; Hooks of the NSIS installer of Tauri (docs/adr/0016-decisoes-da-sprint-6.md).

; The installer keeps the install folder and its language under
; HKCU\Software\pareceredit\ParecerEdit, and its uninstaller removes that key
; only together with the app data (/DELETEAPPDATA). An uninstall leaves no
; key behind; an update (/UPDATE) keeps it, because the new version writes it.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
    DeleteRegKey HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
  ${EndIf}
!macroend
