!include FileFunc.nsh
!include "${__FILEDIR__}\publisher-settings.nsh"

; Tauri invokes this macro in .onInit, before any install hook. MUI's default
; skips its dialog for /S but not /P, so an older updater can wait forever when
; a silent first install never saved a language. Keep manual language selection
; and saved preferences; passive/silent installs use NSIS's OS-language default.
!ifmacrondef MUI_LANGDLL_DISPLAY
  !error "Unsupported Tauri NSIS template: language initialization is missing."
!endif
!macroundef MUI_LANGDLL_DISPLAY

!macro MUI_LANGDLL_DISPLAY
  !insertmacro LGSM_RESTORE_PUBLISHER_SETTINGS
  !define LGSM_LANGUAGE_ID ${__LINE__}
  Push $R0
  ReadRegStr $R0 "${MUI_LANGDLL_REGISTRY_ROOT}" "${MUI_LANGDLL_REGISTRY_KEY}" "${MUI_LANGDLL_REGISTRY_VALUENAME}"
  StrCmp $R0 "" lgsm_language_default_${LGSM_LANGUAGE_ID}
  StrCpy $LANGUAGE $R0
  Goto lgsm_language_ready_${LGSM_LANGUAGE_ID}

  lgsm_language_default_${LGSM_LANGUAGE_ID}:
    IfSilent lgsm_language_ready_${LGSM_LANGUAGE_ID}
    StrCmp $PassiveMode 1 lgsm_language_ready_${LGSM_LANGUAGE_ID}
    ; The language/codepage list comes from the configured MUI_LANGUAGE entries.
    LangDLL::LangDialog "Installer Language" "Please select a language." AC ${MUI_LANGDLL_LANGUAGES_CP} ""
    Pop $R0
    StrCmp $R0 "cancel" 0 lgsm_language_selected_${LGSM_LANGUAGE_ID}
    Pop $R0
    Abort

  lgsm_language_selected_${LGSM_LANGUAGE_ID}:
    StrCpy $LANGUAGE $R0
  lgsm_language_ready_${LGSM_LANGUAGE_ID}:
    Pop $R0
  !undef LGSM_LANGUAGE_ID
!macroend

!include "${__FILEDIR__}\retired-resources.nsh"

; Tauri loads process.nsh after this file. Replace its shutdown prompt when
; compiling the install section, before either section expands the check.
!define LGSM_PROCESS_GUARD "${__FILEDIR__}\process-guard.nsh"
!macro NSIS_HOOK_PREINSTALL
  !include "${LGSM_PROCESS_GUARD}"
!macroend

!macro NSIS_HOOK_POSTINSTALL
  !insertmacro LGSM_REMOVE_RETIRED_RESOURCES ""
  !insertmacro LGSM_RETIRE_PUBLISHER_SETTINGS
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; This hook precedes Tauri's own guard, so check before touching any files.
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  !insertmacro LGSM_REMOVE_RETIRED_RESOURCES "un."
!macroend
