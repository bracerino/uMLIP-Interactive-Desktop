; Setup program for Windows. Per user, no administrator rights. Made by package.sh.
Unicode true
!include MUI2.nsh
!define NAME "uMLIP-Interactive"
!define EXE "umlip-interactive.exe"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "Software\${NAME}" "folder"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define MUI_ICON "${STAGE}\icon.ico"
!define MUI_UNICON "${STAGE}\icon.ico"
!define MUI_WELCOMEPAGE_TEXT "This installs the program itself.$\r$\n$\r$\nWhen it starts for the first time you select the models you want to use. Their environments are then downloaded into the folder chosen here; each takes several GB, so choose a disk with enough space."
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${NAME} and select the models"
!define MUI_DIRECTORYPAGE_TEXT_TOP "The program and the environments of the models are put in this folder. Choose a disk with enough space: each model family takes about 1 to 8 GB."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Only our own folders and files are removed, never the whole folder the user chose.
!macro Clear
  nsExec::Exec 'taskkill /F /IM ${EXE}'
  Sleep 1200
  RMDir /r "$INSTDIR\python"
  RMDir /r "$INSTDIR\dist"
  RMDir /r "$INSTDIR\envs"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\uv.exe"
  Delete "$INSTDIR\icon.ico"
  Delete "$INSTDIR\icon.png"
  Delete "$INSTDIR\installed"
!macroend

Section
  !insertmacro Clear
  SetOutPath "$INSTDIR"
  File /r "${STAGE}\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\icon.ico"
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "Software\${NAME}" "folder" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  !insertmacro Clear
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\${NAME}"
  Delete "$INSTDIR\uninstall.exe"
  ; the environments: where location.txt says, or inside the program folder
  StrCpy $0 "$INSTDIR\models"
  StrCpy $1 $0
  IfFileExists "$0\location.txt" 0 known
    FileOpen $2 "$0\location.txt" r
    FileRead $2 $1
    FileClose $2
  known:
  IfFileExists "$1\envs\*.*" 0 done
  MessageBox MB_YESNO|MB_ICONQUESTION "Also delete the downloaded model environments in$\r$\n$1 ?$\r$\n$\r$\nYour results are kept." /SD IDNO IDNO done
  ; \\?\ : some files have longer paths than Windows programs usually take
  nsExec::Exec 'cmd /c rmdir /s /q "\\?\$1\envs"'
  nsExec::Exec 'cmd /c rmdir /s /q "\\?\$1\cache"'
  nsExec::Exec 'cmd /c rmdir /s /q "\\?\$1\python"'
  nsExec::Exec 'cmd /c rmdir /s /q "\\?\$1\gpumd"'
  Delete "$0\location.txt"
  RMDir "$1"
  RMDir "$0"
  done:
  RMDir "$INSTDIR"
SectionEnd
