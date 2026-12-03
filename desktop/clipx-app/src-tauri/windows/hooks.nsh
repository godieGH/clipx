; Optional components (NSIS installer only).
;
; The installer shows a components page (MUI_PAGE_COMPONENTS, added to the
; template, see "; CLIPX:" markers in windows\installer.nsi):
;   - ClipX app and core  required (read-only, always selected)
;   - Send with ClipX     optional, selected by default
;   - clipx command line  optional, NOT selected by default
;
; The template still copies every externalBin in one loop, so an unselected
; component is deleted right after that copy (copy + delete, see
; ClipxApplyComponents). The choices are remembered in HKCU and preselect the
; page on updates and reinstalls (also for silent / passive installs).
;
; Silent installs (/S, and the updater's /P) use those remembered choices, or
; the defaults above on a first install. Optional overrides:
;   /NOSEND   do not install Send with ClipX
;   /CLI      install the clipx command-line tool
;
; CLI: clipx.exe stays in $INSTDIR. Only $INSTDIR\cli (holding the clipx.cmd
; shim and nothing else) goes on the user PATH, so clipx-core, clipx-send and
; clipx-app are not reachable from PATH.

!include Sections.nsh

Var ClipxSend
Var ClipxCli

!define CLIPX_REG_KEY "Software\godiegh\Clipx"

; ---- stop a leftover core (see "; CLIPX:" in installer.nsi) ----
; The core is a separate process that can outlive the app. The installer calls
; this right after the app has been closed, so the app's watchdog is gone and
; cannot restart it. Killing by image name also catches a core started by the
; CLI. A transfer in progress is lost; nothing else is kept only in the core.
!macro CLIPX_STOP_CORE
  nsExec::Exec 'taskkill /F /T /IM clipx-core.exe'
  Pop $0
  Sleep 500
!macroend

; ---- user PATH helpers (registry value stays unexpanded, REG_EXPAND_SZ) ----
!macro CLIPX_PATH_ADD
  nsExec::ExecToLog `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d='$INSTDIR\cli'; $$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment',$$true); $$p=[string]$$k.GetValue('Path','',[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); $$a=@($$p -split ';' | Where-Object { $$_ -and ($$_ -ne $$d) }); $$k.SetValue('Path',(($$a+$$d) -join ';'),[Microsoft.Win32.RegistryValueKind]::ExpandString); $$k.Close()"`
  Pop $0
  System::Call 'user32::SendMessageTimeoutW(p 0xffff, i 0x1A, p 0, w "Environment", i 2, i 5000, *p .r0)'
!macroend

!macro CLIPX_PATH_REMOVE
  nsExec::ExecToLog `powershell -NoProfile -ExecutionPolicy Bypass -Command "$$d='$INSTDIR\cli'; $$k=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment',$$true); $$p=[string]$$k.GetValue('Path','',[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); $$a=@($$p -split ';' | Where-Object { $$_ -and ($$_ -ne $$d) }); $$k.SetValue('Path',($$a -join ';'),[Microsoft.Win32.RegistryValueKind]::ExpandString); $$k.Close()"`
  Pop $0
  System::Call 'user32::SendMessageTimeoutW(p 0xffff, i 0x1A, p 0, w "Environment", i 2, i 5000, *p .r0)'
!macroend

; ---- components: sections, descriptions and the two helper functions ----
; Inserted by the template right after Section Install, so the section
; indexes (${SecClipx...}) exist for the functions below. The functions are
; called from .onInit and from NSIS_HOOK_POSTINSTALL (forward Calls are fine).
!macro NSIS_HOOK_COMPONENTS

  ; Empty on purpose: these sections only carry the checkbox, the work is done
  ; in ClipxApplyComponents.
  Section "Send with ClipX (Explorer right-click)" SecClipxSend
  SectionEnd

  Section /o "clipx command-line tool" SecClipxCli
  SectionEnd

  !insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SecClipxMain} "The ClipX app and its background service. Always installed."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecClipxSend} "Adds $\"Send with ClipX$\" to the Explorer right-click menu (installs clipx-send.exe)."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecClipxCli} "Installs the clipx command and adds it to your PATH. Only clipx is exposed; the other ClipX programs stay off PATH."
  !insertmacro MUI_FUNCTION_DESCRIPTION_END

  ; Called from .onInit: lock the required section, then preselect the optional
  ; ones from the previous install, then apply command-line overrides.
  Function ClipxInitComponents
    Push $0

    !insertmacro SelectSection ${SecClipxMain}
    !insertmacro SetSectionFlag ${SecClipxMain} ${SF_RO}

    ReadRegStr $0 HKCU "${CLIPX_REG_KEY}" "SendWithClipx"
    ${If} $0 == "1"
      !insertmacro SelectSection ${SecClipxSend}
    ${ElseIf} $0 == "0"
      !insertmacro UnselectSection ${SecClipxSend}
    ${EndIf}

    ReadRegStr $0 HKCU "${CLIPX_REG_KEY}" "Cli"
    ${If} $0 == "1"
      !insertmacro SelectSection ${SecClipxCli}
    ${ElseIf} $0 == "0"
      !insertmacro UnselectSection ${SecClipxCli}
    ${EndIf}

    ${GetOptions} $CMDLINE "/NOSEND" $0
    ${IfNot} ${Errors}
      !insertmacro UnselectSection ${SecClipxSend}
    ${EndIf}

    ${GetOptions} $CMDLINE "/CLI" $0
    ${IfNot} ${Errors}
      !insertmacro SelectSection ${SecClipxCli}
    ${EndIf}

    Pop $0
  FunctionEnd

  ; Called from NSIS_HOOK_POSTINSTALL (inside Section Install, after the
  ; template copied every externalBin).
  Function ClipxApplyComponents
    Push $0

    SectionGetFlags ${SecClipxSend} $0
    IntOp $ClipxSend $0 & ${SF_SELECTED}
    SectionGetFlags ${SecClipxCli} $0
    IntOp $ClipxCli $0 & ${SF_SELECTED}

    ; ---- Send with ClipX ----
    ${If} $ClipxSend = 1
      WriteRegStr HKCU "Software\Classes\*\shell\ClipX" "" "Send with ClipX"
      WriteRegStr HKCU "Software\Classes\*\shell\ClipX" "Icon" "$INSTDIR\clipx-app.exe,0"
      WriteRegStr HKCU "Software\Classes\*\shell\ClipX\command" "" '"$INSTDIR\clipx-send.exe" "%1"'
    ${Else}
      Delete "$INSTDIR\clipx-send.exe"
      DeleteRegKey HKCU "Software\Classes\*\shell\ClipX"
    ${EndIf}

    ; ---- clipx CLI + PATH shim ----
    ${If} $ClipxCli = 1
      CreateDirectory "$INSTDIR\cli"
      FileOpen $0 "$INSTDIR\cli\clipx.cmd" w
      FileWrite $0 "@echo off$\r$\n"
      FileWrite $0 '"%~dp0..\clipx.exe" %*$\r$\n'
      FileClose $0
      !insertmacro CLIPX_PATH_ADD
    ${Else}
      ; Deselected on a reinstall: undo an earlier CLI install (only touch the
      ; PATH when our shim is there, so a fresh install never rewrites it).
      ${If} ${FileExists} "$INSTDIR\cli\clipx.cmd"
        !insertmacro CLIPX_PATH_REMOVE
        Delete "$INSTDIR\cli\clipx.cmd"
        RMDir "$INSTDIR\cli"
      ${EndIf}
      Delete "$INSTDIR\clipx.exe"
    ${EndIf}

    ; Remember the choices for the next update / reinstall.
    WriteRegStr HKCU "${CLIPX_REG_KEY}" "SendWithClipx" "$ClipxSend"
    WriteRegStr HKCU "${CLIPX_REG_KEY}" "Cli" "$ClipxCli"

    Pop $0
  FunctionEnd

!macroend


!macro NSIS_HOOK_POSTINSTALL
  Call ClipxApplyComponents
!macroend


!macro NSIS_HOOK_PREUNINSTALL

  ; Explorer integration
  DeleteRegKey HKCU "Software\Classes\*\shell\ClipX"

  ; Remove the shim directory from the user PATH, then delete it. Only when our
  ; shim exists, so a CLI-less install never rewrites the user's Path.
  ${If} ${FileExists} "$INSTDIR\cli\clipx.cmd"
    !insertmacro CLIPX_PATH_REMOVE
    Delete "$INSTDIR\cli\clipx.cmd"
    RMDir "$INSTDIR\cli"
  ${EndIf}

  ; Forget the remembered component choices only on a real uninstall with
  ; "delete app data" ticked (same rule the template uses for its own keys), so
  ; "uninstall before installing" during an upgrade keeps the preselection.
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    DeleteRegKey HKCU "${CLIPX_REG_KEY}"
  ${EndIf}

!macroend
