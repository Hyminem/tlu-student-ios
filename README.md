# TLU Student iOS (Rust + Dioxus 0.7)

Ứng dụng di động iOS cá nhân viết **100% bằng Rust** (sử dụng [Dioxus 0.7](https://dioxuslabs.com/) + `reqwest` với `rustls`), gọi trực tiếp API cổng sinh viên `https://sinhvien1.tlu.edu.vn` không qua máy chủ trung gian.

## Tính năng

- **Lịch học**: Chế độ **Hôm nay** (danh sách ca học trong ngày, phòng, tòa nhà, giảng viên) và **Lưới tuần** (Thứ 2 – Chủ nhật × Tiết 1 – 15, chuyển tuần, chọn học kỳ, chạm vào ô để xem chi tiết).
- **Lịch thi**: Chọn học kỳ, đợt thi, thi lần 1/2, đếm ngược ngày thi, SBD, phòng thi, hình thức thi.
- **Đăng ký môn**: Tìm kiếm môn/lớp, lọc môn đã chọn / còn chỗ, **cảnh báo trùng lịch tự động** (so sánh thứ, tiết và khoảng tuần với các lớp đã chọn & TKB hiện tại), đăng ký / hủy trực tiếp.
- **Học phí**: Tổng phải nộp, đã nộp, còn nợ, thanh tiến độ và chi tiết từng khoản thu theo học kỳ.
- **Điểm, Tiến độ CTĐT & Cải thiện GPA**:
  - **Bảng điểm**: Tự động tính GPA tích lũy (hệ 4.0 & hệ 10.0), xử lý môn học lại/cải thiện, loại trừ môn không tính GPA (GDTC/GDQP), lọc điểm & GPA theo từng học kỳ.
  - **Tiến độ Chương trình đào tạo**: Hiển thị % hoàn thành CTĐT, số tín chỉ đã tích lũy / tổng tín chỉ yêu cầu / tín chỉ còn lại (tách riêng tín chỉ tính GPA), chi tiết từng khối kiến thức và danh sách môn đã đạt / chưa học.
  - **Cải thiện GPA mục tiêu (B / A — thang điểm TLU A=4, B=3, C=2, D=1, F=0)**: Nhập mục tiêu GPA (Khá 2.50, Giỏi 3.20, Xuất sắc 3.60 hoặc tùy chỉnh), tự động xếp hạng các môn có thể học cải thiện theo mức tăng GPA lớn nhất, gợi ý gói tối ưu nâng lên **B (3.0)** hoặc **A (4.0)**, hỗ trợ tính kèm số tín chỉ chưa học của CTĐT và mô phỏng trực tiếp từng môn.
- **Chế độ Demo**: Xem thử toàn bộ giao diện ngay lập tức mà không cần đăng nhập.

## Cấu trúc dự án

```text
tlu-ios/
├── Cargo.toml
├── Dioxus.toml
├── .github/workflows/ios-build.yml   # Tự động build file .ipa không cần máy Mac
└── crates/
    ├── tlu-core/                     # Thư viện lõi thuần Rust (API client, TKB, trùng lịch, CTĐT, GPA)
    └── tlu-app/                      # Giao diện iOS thuần Rust (Dioxus 0.7)
```

## API `sinhvien1.tlu.edu.vn` đã tích hợp

- `POST /education/oauth/token` (OAuth2 `grant_type=password`, `client_id=education_client`, `client_secret=password`, tự động gắn cả `Authorization: Bearer` và `Cookie: token=...`)
- `GET /education/api/users/getCurrentUser`
- `GET /education/api/semester/semester_info` & `/education/api/schoolyear/1/10000` & `/education/api/coursehour/1/1000`
- `GET /education/api/StudentCourseSubject/studentLoginUser/{semesterId}`
- `GET /education/api/registerperiod/find/{semesterId}`
- `GET /education/api/semestersubjectexamroom/getListRoomByStudentByLoginUser/{semesterId}/{periodId}/{round}`
- `GET /education/api/student/viewstudentpayablebyLoginUser`
- `GET /education/api/studentsubjectmark/getListStudentMarkBySemesterByLoginUser/0`
- `GET /education/api/studentsummarymark/getbystudent` & `/education/api/student/getstudentbylogin`
- `GET /education/api/studentsubjectmark/checkFinishedEducationProgramOfStudent/tree/studentId/{programId}` (fallback `/education/api/programsubject/tree/{programId}/1/10000`)
- `GET /education/api/cs_reg_mongo/findByPeriod/{personId}/{periodId}`
- `POST /education/api/cs_reg_mongo/add-register/{personId}/{periodId}`
- `DELETE /education/api/cs_reg_mongo/remove-register/{personId}/{periodId}`

## Cách chạy & cài lên iPhone

### Cách 1: Trên máy Mac (có Xcode)

1. Cài đặt Rust iOS targets và Dioxus CLI:
   ```bash
   rustup target add aarch64-apple-ios aarch64-apple-ios-sim
   cargo install dioxus-cli --version 0.7.10
   ```
2. Chạy trên iOS Simulator:
   ```bash
   cd crates/tlu-app
   dx serve --platform ios
   ```
3. Build cài lên iPhone thật (hoặc tạo `.app` để ký qua Xcode):
   ```bash
   cd crates/tlu-app
   dx bundle --platform ios --device true --release
   ```

### Cách 2: Không có máy Mac (Build `.ipa` tự động bằng GitHub Actions)

1. Push thư mục này lên repository GitHub của bạn (chế độ **Private** cho cá nhân).
2. Vào tab **Actions** → chạy workflow **Build iOS App (.ipa)**.
3. Tải artifact `TLUStudent-iOS-unsigned-ipa` (`TLUStudent-unsigned.ipa`).
4. Cài lên iPhone bằng **SideStore**, **AltStore**, hoặc **Sideloadly** bằng Apple ID cá nhân.

## Chạy kiểm thử cục bộ

```bash
cargo test -p tlu-core
cargo test -p tlu-app --no-default-features --features ssr
```
