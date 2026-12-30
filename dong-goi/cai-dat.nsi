; Bộ cài cho riêng tài khoản đang dùng, không cần quyền admin. Build: makensis cai-dat.nsi (sau khi cargo build --release).
Unicode true
!include MUI2.nsh
!include x64.nsh
!include FileFunc.nsh
!ifndef BAN
  !define BAN "0.3.12"
!endif
!define TEN "HM-taskbar"
!define GO "Software\Microsoft\Windows\CurrentVersion\Uninstall\ThanhRieng"
!define NGUON "..\target\release"

Name "${TEN}"
OutFile "HM-taskbar-${BAN}-cai-dat.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\ThanhRieng"
SetCompressor /SOLID lzma
BrandingText "${TEN} ${BAN}"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "ben-trai.bmp"
!define MUI_WELCOMEPAGE_TEXT "${TEN} thay taskbar, thông báo, công cụ chụp màn hình và Task Manager. App không sửa file nào của Windows. Tắt app thì taskbar cũ hiện lại.$\r$\n$\r$\nNên tắt PixelPerch, Venu và Argus trước, vì các app này cũng ẩn taskbar và thông báo.$\r$\n$\r$\nCài xong, bấm chuột phải vào thanh rồi chọn Cài đặt để đổi bố cục, màu và bật khởi động cùng Windows."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\thanh-rieng.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Vietnamese"

VIProductVersion "${BAN}.0"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "ProductName" "${TEN}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "FileDescription" "Bộ cài ${TEN}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "FileVersion" "${BAN}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "LegalCopyright" "Xem GIAY-PHEP.txt"

; Nhờ app tự đóng để nó trả taskbar, rồi chờ nó thoát hẳn.
!macro DONG_APP
  FindWindow $0 "ThanhRieng.TrangMay"
  ${If} $0 <> 0
    SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=2000
    Sleep 1000
    FindWindow $0 "ThanhRieng.TrangMay"
    ${If} $0 <> 0
      MessageBox MB_ICONEXCLAMATION "Quản lý máy vẫn đang mở. Hãy đóng cửa sổ đó rồi chạy lại." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
  FindWindow $0 "ThanhRieng.Thanh"
  ${If} $0 <> 0
    SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=5000
    ${For} $1 1 80
      Sleep 100
      FindWindow $0 "ThanhRieng.Thanh"
      ${If} $0 = 0
        ${Break}
      ${EndIf}
    ${Next}
    Sleep 1000
  ${EndIf}
!macroend

; File còn bị giữ thì bộ cài chạy ngầm lặng lẽ bỏ qua, máy vẫn chạy bản cũ. Nên chờ mở được để ghi rồi mới chép.
!macro CHO_FILE TEP
  ${If} ${FileExists} "${TEP}"
    ${For} $1 1 150
      ClearErrors
      FileOpen $0 "${TEP}" a
      ${IfNot} ${Errors}
        FileClose $0
        ${Break}
      ${EndIf}
      Sleep 100
    ${Next}
    ${If} ${Errors}
      MessageBox MB_ICONEXCLAMATION "File ${TEP} đang bị giữ nên chưa cài được. Hãy khởi động lại máy rồi chạy lại bộ cài." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
!macroend

Section
  !insertmacro DONG_APP
  !insertmacro CHO_FILE "$INSTDIR\thanh-rieng.exe"
  !insertmacro CHO_FILE "$INSTDIR\thanh-rieng-canh.exe"
  SetOutPath "$INSTDIR"
  File "${NGUON}\thanh-rieng.exe"
  File "${NGUON}\thanh-rieng-canh.exe"
  File "${NGUON}\thanh-rieng-may.exe"
  File "GIAY-PHEP.txt"
  WriteUninstaller "$INSTDIR\go-cai-dat.exe"
  ; Trước 0.3.1 app tên là Thanh riêng.
  Delete "$SMPROGRAMS\Thanh riêng.lnk"
  Delete "$SMPROGRAMS\Thanh riêng - trả lại taskbar Windows.lnk"
  CreateShortcut "$SMPROGRAMS\${TEN}.lnk" "$INSTDIR\thanh-rieng.exe"
  CreateShortcut "$SMPROGRAMS\${TEN} - trả lại taskbar Windows.lnk" "$INSTDIR\thanh-rieng-canh.exe"
  WriteRegStr HKCU "${GO}" "DisplayName" "${TEN}"
  WriteRegStr HKCU "${GO}" "DisplayVersion" "${BAN}"
  WriteRegStr HKCU "${GO}" "DisplayIcon" "$INSTDIR\thanh-rieng.exe"
  WriteRegStr HKCU "${GO}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${GO}" "UninstallString" '"$INSTDIR\go-cai-dat.exe"'
  WriteRegStr HKCU "${GO}" "QuietUninstallString" '"$INSTDIR\go-cai-dat.exe" /S'
  WriteRegDWORD HKCU "${GO}" "NoModify" 1
  WriteRegDWORD HKCU "${GO}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${GO}" "EstimatedSize" $0
SectionEnd

Section Uninstall
  !insertmacro DONG_APP
  ; Phần quyền admin: thay Task Manager, đo nhiệt độ. Phải gỡ trước khi xoá file.
  ${If} ${FileExists} "$PROGRAMFILES64\ThanhRieng\thanh-rieng-may.exe"
    ExecShellWait "runas" "$INSTDIR\thanh-rieng-may.exe" "go"
    ${If} ${FileExists} "$PROGRAMFILES64\ThanhRieng\thanh-rieng-may.exe"
      MessageBox MB_ICONEXCLAMATION "Chưa gỡ được phần quyền admin. Hãy chạy lại trình gỡ và bấm Yes khi Windows hỏi quyền." /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
  nsExec::Exec 'schtasks /Delete /TN "ThanhRieng-tu-chay" /F'
  Pop $0
  Delete "$INSTDIR\thanh-rieng.exe"
  Delete "$INSTDIR\thanh-rieng-canh.exe"
  Delete "$INSTDIR\thanh-rieng-may.exe"
  Delete "$INSTDIR\GIAY-PHEP.txt"
  Delete "$INSTDIR\cai-dat.toml"
  Delete "$INSTDIR\lich-su.bin"
  Delete "$INSTDIR\cai-dat.tam"
  Delete "$INSTDIR\lich-su.tam"
  ; Ghi chú, việc cần nhắc và mục clipboard đã ghim là của người dùng: hỏi rồi mới xoá, gỡ ngầm thì để lại.
  ${If} ${FileExists} "$INSTDIR\so-tay.*"
  ${OrIf} ${FileExists} "$INSTDIR\ghim-clipboard\*.*"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Xoá luôn ghi chú, lời nhắc và mục clipboard bạn đã ghim?" /SD IDNO IDNO giu_so
    Delete "$INSTDIR\ghim-clipboard\*.txt"
    Delete "$INSTDIR\ghim-clipboard\*.png"
    Delete "$INSTDIR\ghim-clipboard\*.tam"
    RMDir "$INSTDIR\ghim-clipboard"
    Delete "$INSTDIR\so-tay.toml"
    Delete "$INSTDIR\so-tay.tam"
    Delete "$INSTDIR\so-tay.hong"
    giu_so:
  ${EndIf}
  Delete "$INSTDIR\go-cai-dat.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${TEN}.lnk"
  Delete "$SMPROGRAMS\${TEN} - trả lại taskbar Windows.lnk"
  DeleteRegKey HKCU "${GO}"
SectionEnd
