; Optional components (NSIS installer only).
;
; The installer shows a components page (MUI_PAGE_COMPONENTS, added to the
; template, see "; CLIPX:" markers in windows\installer.nsi):
;   - Clipx app and core  required (read-only, always selected)
;   - Send with Clipx     optional, selected by default
;   - clipx command line  optional, NOT selected by default
;
; The template still copies every externalBin in one loop, so an unselected
; component is deleted right after that copy (copy + delete, see
; ClipxApplyComponents). The choices are remembered in HKCU and preselect the
; page on updates and reinstalls (also for silent / passive installs).
;
; Silent installs (/S, and the updater's /P) use those remembered choices, or
; the defaults above on a first install. Optional overrides:
;   /NOSEND   do not install Send with Clipx
;   /CLI      install the clipx command-line tool
;
; CLI: clipx.exe stays in $INSTDIR. Only $INSTDIR\cli (holding the clipx.cmd
; shim and nothing else) goes on the user PATH, so clipx-core, clipx-send and
; clipx-app are not reachable from PATH.

!include Sections.nsh

Var ClipxSend
Var ClipxCli

!define CLIPX_REG_KEY "Software\godiegh\Clipx"

; Firewall: clipx-core.exe accepts connections from the local subnet only, on
; any port (the transport port is dynamic when 8080 is taken). All network
; profiles are included because Windows classes hotspots and new networks as
; Public. This needs one administrator prompt; /NOFIREWALL skips it.
!define CLIPX_FW_TCP "Clipx local network (TCP-In)"
!define CLIPX_FW_UDP "Clipx local network (UDP-In)"

; Leaves "0" in $0 only if both rules exist. Needs no elevation.
!macro CLIPX_FW_CHECK
  nsExec::Exec 'netsh advfirewall firewall show rule name="${CLIPX_FW_TCP}"'
  Pop $0
  ${If} $0 == 0
    nsExec::Exec 'netsh advfirewall firewall show rule name="${CLIPX_FW_UDP}"'
    Pop $0
  ${EndIf}
!macroend

; Only rules with Clipx's names and program are deleted, never anyone else's.
!define CLIPX_FW_DELETE `netsh advfirewall firewall delete rule name="${CLIPX_FW_TCP}" program="$INSTDIR\clipx-core.exe" & netsh advfirewall firewall delete rule name="${CLIPX_FW_UDP}" program="$INSTDIR\clipx-core.exe"`
!define CLIPX_FW_ADD `netsh advfirewall firewall add rule name="${CLIPX_FW_TCP}" dir=in action=allow program="$INSTDIR\clipx-core.exe" protocol=TCP remoteip=localsubnet profile=any & netsh advfirewall firewall add rule name="${CLIPX_FW_UDP}" dir=in action=allow program="$INSTDIR\clipx-core.exe" protocol=UDP remoteip=localsubnet profile=any`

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
  Section "Send with Clipx (Explorer right-click)" SecClipxSend
  SectionEnd

  Section /o "clipx command-line tool" SecClipxCli
  SectionEnd

  !insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
    !insertmacro MUI_DESCRIPTION_TEXT ${SecClipxMain} "The Clipx app and its background service. Always installed."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecClipxSend} "Adds $\"Send with Clipx$\" to the Explorer right-click menu (installs clipx-send.exe)."
    !insertmacro MUI_DESCRIPTION_TEXT ${SecClipxCli} "Installs the clipx command and adds it to your PATH. Only clipx is exposed; the other Clipx programs stay off PATH."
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

  Function ClipxFirewallInstall
    Push $0
    Push $1

    ${GetOptions} $CMDLINE "/NOFIREWALL" $0
    ${IfNot} ${Errors}
      Goto fw_done
    ${EndIf}

    ; Already set up for this location: no prompt on updates and repairs.
    ReadRegStr $1 HKCU "${CLIPX_REG_KEY}" "FirewallDir"
    ${If} $1 == $INSTDIR
      !insertmacro CLIPX_FW_CHECK
      ${If} $0 == 0
        Goto fw_done
      ${EndIf}
    ${EndIf}

    ; An unattended install must not wait on a prompt nobody will answer.
    ${If} ${Silent}
      UserInfo::GetAccountType
      Pop $0
      ${If} $0 != "Admin"
        Goto fw_done
      ${EndIf}
    ${EndIf}

    ExecShellWait "runas" "$SYSDIR\cmd.exe" '/C ${CLIPX_FW_DELETE} & ${CLIPX_FW_ADD}' SW_HIDE

    !insertmacro CLIPX_FW_CHECK
    ${If} $0 == 0
      WriteRegStr HKCU "${CLIPX_REG_KEY}" "FirewallDir" "$INSTDIR"
    ${ElseIf} $PassiveMode <> 1
      MessageBox MB_OK|MB_ICONEXCLAMATION "Clipx was installed, but it was not allowed through Windows Firewall, so other devices may be unable to connect to this computer. Run the installer again and accept the administrator request to fix this." /SD IDOK
    ${EndIf}

  fw_done:
    Pop $1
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

    ; ---- Send with Clipx ----
    ${If} $ClipxSend = 1
      WriteRegStr HKCU "Software\Classes\*\shell\ClipX" "" "Send with Clipx"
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
  Call ClipxFirewallInstall
!macroend


!macro NSIS_HOOK_PREUNINSTALL

  ; Firewall rules stay across updates and go on a real uninstall.
  ${If} $UpdateMode <> 1
    Push $0
    !insertmacro CLIPX_FW_CHECK
    ${If} $0 == 0
      ExecShellWait "runas" "$SYSDIR\cmd.exe" '/C ${CLIPX_FW_DELETE}' SW_HIDE
    ${EndIf}
    DeleteRegValue HKCU "${CLIPX_REG_KEY}" "FirewallDir"
    Pop $0
  ${EndIf}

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
