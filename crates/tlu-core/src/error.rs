use thiserror::Error;

/// Unified error type for all TLU API and domain operations.
#[derive(Debug, Error)]
pub enum TluError {
    #[error("Sai mã sinh viên hoặc mật khẩu.")]
    InvalidCredentials,

    #[error("Phiên đăng nhập đã hết hạn. Vui lòng đăng nhập lại.")]
    SessionExpired,

    #[error("Không thể kết nối đến sinhvien1.tlu.edu.vn: {0}")]
    Network(String),

    #[error("Lỗi máy chủ TLU (HTTP {status}): {message}")]
    Server { status: u16, message: String },

    #[error("Dữ liệu trả về từ hệ thống không hợp lệ: {0}")]
    Parse(String),

    #[error("Thao tác đăng ký môn thất bại: {0}")]
    RegistrationFailed(String),

    #[error("Lỗi lưu trữ cục bộ: {0}")]
    Storage(String),

    #[error("Chưa đăng nhập tài khoản sinh viên.")]
    Unauthenticated,
}

pub type TluResult<T> = Result<T, TluError>;
