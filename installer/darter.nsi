; Darter per-user installer (no admin rights needed).
; Build: makensis -DVERSION=0.4.0 darter.nsi  (-DEXE= and -DEXEW= to point at other exe files)

Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!ifndef VERSION
  !error "Pass -DVERSION=x.y.z"
!endif
!ifndef EXE
  !define EXE "..\target\x86_64-pc-windows-gnu\release\darter.exe"
!endif
!ifndef EXEW
  !define EXEW "..\target\x86_64-pc-windows-gnu\release\darterw.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "Darter-Setup-${VERSION}.exe"
!endif

!define APP "Darter"
!define PUBLISHER "Musa Turhan"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Darter"
!define MENU_KEY1 "Software\Classes\Directory\Background\shell\Darter"
!define MENU_KEY2 "Software\Classes\Directory\shell\Darter"
!define MENU_KEY3 "Software\Classes\Drive\shell\Darter"
!define MENU_KEY4 "Software\Classes\Folder\shell\Darter"

Name "${APP} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Darter"
BrandingText "${APP} ${VERSION}  ·  ${PUBLISHER}"
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${APP}"
VIAddVersionKey /LANG=1033 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP} Setup"
VIAddVersionKey /LANG=1033 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (c) ${PUBLISHER}. MIT License."

!include "MUI2.nsh"
!include "WinMessages.nsh"
!include "LogicLib.nsh"

!define MUI_ICON "..\assets\darter.ico"
!define MUI_UNICON "..\assets\darter.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_LANGDLL_ALLLANGUAGES

; Look: logo panel on the welcome and finish pages, logo in the header.
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "header.bmp"
!define MUI_INSTFILESPAGE_PROGRESSBAR "smooth"
!define MUI_INSTFILESPAGE_COLORS "E0E7FF 1E1B4B"
!define MUI_LANGDLL_WINDOWTITLE "Darter"

!define MUI_WELCOMEPAGE_TITLE "$(WelcomeTitle)"
!define MUI_WELCOMEPAGE_TEXT "$(WelcomeText)"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "$(FinishTitle)"
!define MUI_FINISHPAGE_TEXT "$(FinishText)"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION OpenHelp
!define MUI_FINISHPAGE_RUN_TEXT "$(FinishRun)"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_RESERVEFILE_LANGDLL

LangString WelcomeTitle ${LANG_TURKISH} "Darter ${VERSION} kurulumuna hoş geldiniz"
LangString WelcomeTitle ${LANG_ENGLISH} "Welcome to Darter ${VERSION} Setup"
LangString WelcomeText ${LANG_TURKISH} "Darter, binlerce küçük dosyayı paralel kopyalayan hızlı bir kopyalama aracıdır.$\r$\n$\r$\n• Sağ tık menüsünde Darter ile yapıştır$\r$\n• Yüzde, hız ve İptal düğmeli kopyalama penceresi$\r$\n• Aynı adlı dosyalarda değiştir, atla ya da ikisini de tut$\r$\n• Komut satırından da kullanılır$\r$\n$\r$\nYönetici izni gerekmez. Devam etmek için İleri'ye tıklayın."
LangString WelcomeText ${LANG_ENGLISH} "Darter is a fast copy tool that copies thousands of small files in parallel.$\r$\n$\r$\n• Paste with Darter in the right-click menu$\r$\n• A copy window with percentage, speed and a Cancel button$\r$\n• Replace, skip or keep both when a file name is taken$\r$\n• Works from the command line too$\r$\n$\r$\nNo admin rights needed. Click Next to continue."
LangString FinishTitle ${LANG_TURKISH} "Darter hazır"
LangString FinishTitle ${LANG_ENGLISH} "Darter is ready"
LangString FinishText ${LANG_TURKISH} "Gezgin'de dosyaları kopyalayın (Ctrl+C), hedef klasörde sağ tıklayıp Darter ile yapıştır'ı seçin.$\r$\n$\r$\nWindows 11'de bu seçenek Daha fazla seçenek göster altındadır; Shift tuşuna basılı tutup sağ tıklarsanız doğrudan görünür."
LangString FinishText ${LANG_ENGLISH} "Copy files in Explorer (Ctrl+C), right-click in the target folder and pick Paste with Darter.$\r$\n$\r$\nOn Windows 11 it is under Show more options; hold Shift while you right-click to see it directly."
LangString FinishRun ${LANG_TURKISH} "Darter'ı komut satırında aç"
LangString FinishRun ${LANG_ENGLISH} "Open Darter in the command line"
LangString SecMain ${LANG_TURKISH} "Darter (gerekli)"
LangString SecMain ${LANG_ENGLISH} "Darter (required)"
LangString SecPath ${LANG_TURKISH} "Komut satırına ekle (PATH)"
LangString SecPath ${LANG_ENGLISH} "Add to the command line (PATH)"
LangString SecMenu ${LANG_TURKISH} "Sağ tık menüsü: Darter ile yapıştır"
LangString SecMenu ${LANG_ENGLISH} "Right-click menu: Paste with Darter"
LangString SecStart ${LANG_TURKISH} "Başlat menüsü kısayolu"
LangString SecStart ${LANG_ENGLISH} "Start menu shortcut"
LangString MenuLangCode ${LANG_TURKISH} "tr"
LangString MenuLangCode ${LANG_ENGLISH} "en"
LangString MenuFail ${LANG_TURKISH} "Sağ tık menüsü eklenemedi. Sonra komut satırında: darter --install-menu"
LangString MenuFail ${LANG_ENGLISH} "Could not add the right-click menu. Later, run: darter --install-menu"
LangString PathFail ${LANG_TURKISH} "PATH güncellenemedi. Darter'ı tam yoluyla çalıştırabilirsiniz: $INSTDIR\darter.exe"
LangString PathFail ${LANG_ENGLISH} "Could not update PATH. You can run Darter by its full path: $INSTDIR\darter.exe"

Function OpenHelp
  SetOutPath "$PROFILE"
  Exec '"$SYSDIR\cmd.exe" /k ""$INSTDIR\darter.exe" --help"'
FunctionEnd

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Section "!$(SecMain)" SEC_MAIN
  SectionIn RO
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File "/oname=darter.exe" "${EXE}"
  File "/oname=darterw.exe" "${EXEW}"
  File "/oname=README.md" "..\README.md"
  File "/oname=LICENSE.txt" "..\LICENSE"
  File "path.ps1"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Windows Settings > Apps entry
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\darter.exe,0"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  SectionGetSize ${SEC_MAIN} $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0
SectionEnd

Section "$(SecPath)" SEC_PATH
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\path.ps1" -Action add -Dir "$INSTDIR"'
  Pop $0
  ${If} $0 != 0
    DetailPrint "$(PathFail)"
  ${Else}
    WriteRegDWORD HKCU "${UNINST_KEY}" "AddedToPath" 1
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}
SectionEnd

Section "$(SecMenu)" SEC_MENU
  ; The menu speaks the language picked for setup; running setup again rewrites it.
  nsExec::ExecToLog '"$INSTDIR\darter.exe" --install-menu --menu-lang $(MenuLangCode)'
  Pop $0
  ${If} $0 != 0
    DetailPrint "$(MenuFail)"
  ${EndIf}
SectionEnd

Section "$(SecStart)" SEC_START
  SetShellVarContext current
  SetOutPath "$PROFILE"
  ; Opens a terminal in the user's folder with Darter's help on screen.
  CreateShortcut "$SMPROGRAMS\Darter.lnk" "$SYSDIR\cmd.exe" '/k ""$INSTDIR\darter.exe" --help"' "$INSTDIR\darter.exe" 0 SW_SHOWNORMAL "" "Darter"
  WriteRegDWORD HKCU "${UNINST_KEY}" "StartMenu" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current

  ; Right-click menu (both ways, in case darter.exe is already gone)
  ${If} ${FileExists} "$INSTDIR\darter.exe"
    nsExec::ExecToLog '"$INSTDIR\darter.exe" --uninstall-menu'
    Pop $0
  ${EndIf}
  DeleteRegKey HKCU "${MENU_KEY1}"
  DeleteRegKey HKCU "${MENU_KEY2}"
  DeleteRegKey HKCU "${MENU_KEY3}"
  DeleteRegKey HKCU "${MENU_KEY4}"

  ; PATH
  ${If} ${FileExists} "$INSTDIR\path.ps1"
    nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\path.ps1" -Action remove -Dir "$INSTDIR"'
    Pop $0
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
  ${EndIf}

  Delete "$SMPROGRAMS\Darter.lnk"

  Delete "$INSTDIR\darter.exe"
  Delete "$INSTDIR\darterw.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\path.ps1"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd
