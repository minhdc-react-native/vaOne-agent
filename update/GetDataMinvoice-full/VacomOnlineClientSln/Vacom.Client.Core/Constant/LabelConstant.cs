namespace Vacom.Client.Core.Constant
{
    public class LabelConstant
    {
        public const string SUCCESS_DELETE_FOLDER_TEMPLATE = "Xóa mẫu thành công";
        public const string INIT_PLUGIN = "Đang khởi tạo Plugin...";
        public const string PLUGIN_VERSION = "Vacom Plugin Version {0}";

        // Form titles
        public const string FORM_TITLE_GET_DATA = "Tải dữ liệu - {0}";

        // Data type labels
        public const string DATA_TYPE_INVOICE = "hóa đơn";
        public const string DATA_TYPE_PRODUCT = "hàng hoá";
        public const string DATA_TYPE_CUSTOMER = "khách hàng";
        public const string DATA_TYPE_UNIT = "đơn vị tính";

        // Status templates
        public const string STATUS_CONNECTING = "Đang kết nối {0} API...";
        public const string STATUS_LOGGING_IN = "Đang đăng nhập {0}...";
        public const string STATUS_LOGIN_SUCCESS = "Đăng nhập thành công. Đang tải danh sách {0}...";
        public const string STATUS_LOADING_PAGE = "Đang tải trang {0}...";
        public const string STATUS_PROCESSING_PAGE = "Đang xử lý trang {0} ({1} {2})...";
        public const string STATUS_PROCESSING_ITEM = "Đang xử lý {0}: {1}...";
        public const string STATUS_SAVING = "Đang lưu {0}...";
        public const string STATUS_COMPLETED = "Đã thực hiện xong";
        public const string STATUS_PAGE_EMPTY = "Đã tải xong tất cả {0} (Trang {1} trống)";
        public const string STATUS_TOTAL_LABEL = "Tổng số {0}:";
        public const string STATUS_DATE_LABEL = "Ngày:";

        // Error templates
        public const string ERROR_SAVE = "Lưu {0} lỗi: {1}";
        public const string ERROR_LOGIN_FAILED = "Đăng nhập {0} thất bại. Vui lòng kiểm tra thông tin đăng nhập.";
        public const string ERROR_LOAD_DATA = "Lỗi khi tải dữ liệu: {0}";
    }
}
