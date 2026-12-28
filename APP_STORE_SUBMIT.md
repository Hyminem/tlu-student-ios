# Hướng dẫn nộp TLU Student (v1.0.0) lên Apple App Store

## 1. Những yêu cầu kỹ thuật App Store đã tích hợp sẵn trong bản `v1.0.0`
- **App Icon đầy đủ (không alpha, 1024×1024 + `Assets.car`)**: biên dịch tự động qua `xcrun actool` trên macOS CI (`crates/tlu-app/ios/Assets.xcassets/AppIcon.appiconset`).
- **Privacy Manifest (`PrivacyInfo.xcprivacy`)**: bắt buộc từ 01/05/2024 (ITMS-91053), khai báo `NSPrivacyTracking = false`, không thu thập dữ liệu, và mã lý do API chuẩn (`C617.1`, `35F9.1`, `CA92.1`).
- **`Info.plist` chuẩn App Store Connect**:
  - `CFBundleDisplayName` / `CFBundleName` = `TLU Student`
  - `CFBundleShortVersionString` = `1.0.0`, `CFBundleVersion` = số build tự tăng (`github.run_number`)
  - `ITSAppUsesNonExemptEncryption = false` (tuân thủ xuất khẩu mã hóa)
  - `MinimumOSVersion = 15.0` (tối ưu từ iPhone 13 trở lên)
  - `UILaunchScreen` chuẩn iOS 14+ (không lỗi thiếu storyboard `ITMS-90096`)
  - `LSApplicationCategoryType = public.app-category.education`
  - `CFBundleDevelopmentRegion = vi` + `CFBundleLocalizations = [vi, en]`
  - `NSAppTransportSecurity` không bật `NSAllowsArbitraryLoads`.
- **Tuân thủ chính sách trong app (Guidelines 5.1.1 & 5.2.1)**:
  - Màn hình **Chính sách quyền riêng tư & Tuyên bố ứng dụng độc lập** truy cập được cả trước và sau khi đăng nhập.
  - Tính năng **Xóa toàn bộ dữ liệu trên máy & Đăng xuất** (xóa token, cache, danh sách ghim, hủy toàn bộ lịch thông báo cục bộ).
  - Loại bỏ toàn bộ nút thử nghiệm / chế độ Demo / dữ liệu cá nhân mẫu.

## 2. Các bước bạn cần thực hiện trên Apple Developer / App Store Connect
Những bước này yêu cầu tài khoản Apple Developer cá nhân của bạn (không thể làm thay từ phía mã nguồn):

1. **Đăng ký Apple Developer Program** (\$99/năm) tại https://developer.apple.com/programs/.
2. **Tạo App ID & App trên App Store Connect**:
   - Đăng ký Bundle ID riêng thuộc quyền sở hữu của bạn (mặc định trong repo là `com.hyminem.tlustudent` — **không dùng** `vn.edu.tlu.*` nếu không có ủy quyền chính thức của trường).
   - Tạo **iOS Distribution Certificate** (`.p12`) và **App Store Provisioning Profile** (`.mobileprovision`) cho Bundle ID đó.
3. **Ký `.ipa` để tải lên App Store Connect**:
   - Mở Mac có Xcode (hoặc thêm secrets chứng chỉ ký vào GitHub Actions), ký lại `Payload/TluApp.app` với Distribution Certificate + Provisioning Profile rồi tải lên bằng ứng dụng **Transporter** của Apple hoặc `xcrun altool` / `xcrun notarytool`.
4. **Cung cấp URL Chính sách quyền riêng tư (Privacy Policy URL)**:
   - Bật **GitHub Pages** cho thư mục `/docs` của repo (hoặc host file `docs/privacy-policy.html`) và dán đường dẫn đó vào mục **App Privacy → Privacy Policy URL** trên App Store Connect.
   - Trong mục **App Privacy (Nutrition Label)**, chọn **Data Not Collected** (vì ứng dụng không thu thập dữ liệu về máy chủ nhà phát triển).
5. **Chuẩn bị cho Apple App Review**:
   - **Tài khoản dùng thử cho Reviewer (Guideline 2.1)**: Apple bắt buộc phải đăng nhập được vào app để kiểm duyệt. Trong mục **App Review Information → Sign-in required**, cung cấp một tài khoản sinh viên kiểm thử hợp lệ (hoặc ghi chú rõ hướng dẫn).
   - **Ảnh chụp màn hình (Screenshots)**: chụp từ iPhone 6.7"/6.9" (ví dụ iPhone 15 Pro Max / 16 Pro Max) các màn hình: Lịch học, Lưới tuần, Lịch thi, Đăng ký môn (TKB dự kiến), và Điểm/GPA.
   - **Lưu ý quan trọng về Guideline 5.2.1 (Ứng dụng bên thứ ba cho cổng trường)**: Apple đôi khi yêu cầu chứng minh quyền sử dụng tên/thương hiệu trường hoặc quyền truy cập cổng API của bên thứ ba. Ứng dụng đã có tuyên bố độc lập rõ ràng, đồng thời bạn nên đặt tên hiển thị trên App Store mô tả rõ tính chất tiện ích độc lập (ví dụ *"Lịch Học & Tín Chỉ cho SV Thủy Lợi"* nếu Apple yêu cầu không dùng tên viết tắt `TLU` trong tiêu đề Store).
