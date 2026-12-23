; Chatterleaf's own steps in the Windows installer (tauri.windows.conf.json, nsis.installerHooks).
;
; Most people update from the earlier Chatterleaf, which has the same name, maker and folder, so
; the installer simply replaces it. Copies installed before the app was renamed (up to 0.9.0) are
; registered under the name "Quire" instead: the installer would put this app beside that one, and
; the old Start menu and desktop icons would keep opening it. So, after this app is in place:
;   1. a "Quire" copy in another folder is removed with its own uninstaller, run silently (that
;      keeps meetings, settings and recordings: they belong to com.openedtools.notes);
;   2. once it is gone, its icons and registry entries go too;
;   3. icons under the current name are made where the old ones were, since an update started
;      from inside the app makes none.
; If the old copy cannot be removed this time, its registry entry stays, so the next update
; tries again.

!define CL_RENAMED_FROM "Quire"
!define CL_RENAMED_PRODUCT_KEY "Software\${MANUFACTURER}\${CL_RENAMED_FROM}"
!define CL_RENAMED_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${CL_RENAMED_FROM}"

; Microsoft's C++ runtime. The programs start only with it, a new PC does not have it, and one older
; than 14.40 crashes programs made with today's tools. It cannot go inside them, since the speech
; engine (ONNX Runtime) comes ready-made and asks for the separate files. So the files Windows would
; load are looked at, and when they are missing or old Microsoft's own installer is fetched and run,
; as is done for WebView2. It asks for permission itself. The build script checks that the programs
; ask for no other runtime file than the three named here.
!define CL_RUNTIME_URL "https://aka.ms/vs/17/release/vc_redist.x64.exe"
!define CL_RUNTIME_MINOR 40

; Sets $0 to 1 when the runtime is there and new enough, else 0 (uses $1 and $2)
!macro CL_LOOK_FOR_RUNTIME
  StrCpy $0 0
  ; This installer is a 32-bit program: Sysnative is its way to the real System32
  ${If} ${FileExists} "$WINDIR\Sysnative\vcruntime140.dll"
  ${AndIf} ${FileExists} "$WINDIR\Sysnative\msvcp140_1.dll"
    ClearErrors
    GetDLLVersion "$WINDIR\Sysnative\msvcp140.dll" $1 $2
    ${IfNot} ${Errors}
      IntOp $2 $1 & 0xFFFF ; minor
      IntOp $1 $1 >> 16    ; major
      ${If} $1 > 14
        StrCpy $0 1
      ${ElseIf} $1 = 14
      ${AndIf} $2 >= ${CL_RUNTIME_MINOR}
        StrCpy $0 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ClearErrors
!macroend

!macro CL_BRING_RUNTIME
  Push $0
  Push $1
  Push $2
  !insertmacro CL_LOOK_FOR_RUNTIME
  ${If} $0 = 0
    DetailPrint "Getting Microsoft's C++ runtime, which Chatterleaf needs"
    Delete "$TEMP\chatterleaf-vc_redist.x64.exe"
    NSISdl::download "${CL_RUNTIME_URL}" "$TEMP\chatterleaf-vc_redist.x64.exe"
    Pop $1
    ${If} $1 == "success"
      DetailPrint "Installing Microsoft's C++ runtime"
      ExecWait '"$TEMP\chatterleaf-vc_redist.x64.exe" /install /passive /norestart' $1
    ${EndIf}
    Delete "$TEMP\chatterleaf-vc_redist.x64.exe"
    ; Looked at again, whatever the answer was: only the files count
    !insertmacro CL_LOOK_FOR_RUNTIME
    ${If} $0 = 0
      DetailPrint "Microsoft's C++ runtime could not be installed"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Chatterleaf is installed, but it needs Microsoft's Visual C++ runtime to start, and that could not be installed now.$\r$\n$\r$\nGet it from Microsoft, then open Chatterleaf:$\r$\n${CL_RUNTIME_URL}" /SD IDOK
    ${EndIf}
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Push $0 ; the old copy's folder
  Push $1 ; 1 when the old copy had a desktop icon
  Push $2 ; attempts

  ReadRegStr $0 HKCU "${CL_RENAMED_PRODUCT_KEY}" ""
  ${If} $0 != ""
    StrCpy $1 0
    ${IfThen} ${FileExists} "$DESKTOP\${CL_RENAMED_FROM}.lnk" ${|} StrCpy $1 1 ${|}

    ; 1. Remove the old copy when it lives in another folder
    ${If} $0 != $INSTDIR
      ${If} ${FileExists} "$0\${MAINBINARYNAME}.exe"
        DetailPrint "Removing the copy installed under the earlier name ${CL_RENAMED_FROM}"
        ${If} ${FileExists} "$0\uninstall.exe"
          ; _?= runs it from its own folder and waits for it to finish
          ExecWait '"$0\uninstall.exe" /S _?=$0'
        ${EndIf}
        ; A virus scanner may still hold the program for a moment
        StrCpy $2 0
        ${DoWhile} ${FileExists} "$0\${MAINBINARYNAME}.exe"
          Delete "$0\${MAINBINARYNAME}.exe"
          IntOp $2 $2 + 1
          ${IfThen} $2 >= 10 ${|} ${ExitDo} ${|}
          Sleep 500
        ${Loop}
        ${IfNot} ${FileExists} "$0\${MAINBINARYNAME}.exe"
          ; The uninstaller, run in place, cannot delete itself; an empty folder goes with it
          Delete "$0\uninstall.exe"
          RMDir "$0"
        ${EndIf}
      ${EndIf}
    ${EndIf}

    ; 2. Gone (or replaced in this same folder): nothing should name it any more
    ${If} $0 == $INSTDIR
    ${OrIfNot} ${FileExists} "$0\${MAINBINARYNAME}.exe"
      Delete "$SMPROGRAMS\${CL_RENAMED_FROM}.lnk"
      Delete "$DESKTOP\${CL_RENAMED_FROM}.lnk"
      DeleteRegKey HKCU "${CL_RENAMED_UNINSTALL_KEY}"
      DeleteRegKey HKCU "${CL_RENAMED_PRODUCT_KEY}"
    ${EndIf}

    ; 3. Icons under the current name
    ${IfNot} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    ${If} $1 = 1
      ${IfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
        CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
        !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  Pop $2
  Pop $1
  Pop $0

  !insertmacro CL_BRING_RUNTIME
!macroend

; Uninstalled for good (not to be replaced by an update), the daily audio check in Task Scheduler
; goes too: it would start a program that is gone. The program knows the task's name
; (src/retention/task.rs), so it is asked to, before its file is deleted.
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --remove-daily-check'
  ${EndIf}
!macroend
