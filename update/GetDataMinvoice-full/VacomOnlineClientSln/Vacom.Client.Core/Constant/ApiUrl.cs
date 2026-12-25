namespace Vacom.Client.Core.Constant
{
    public class ApiUrl
    {
        /* VACOM URL */
        public const string GET_INFO_VOUCHER = "/VacomClient/GetInfoVoucher?code={0}";
        public const string GET_TEMPLATE_FILE_VOUCHER = "/VacomClient/GetTemplateFileVoucher?code={0}&lang={1}";
        public const string GET_DATA_VOUCHER = "/VacomClient/GetDataVoucher";
        public const string GET_DATA_REPORT = "/VacomClient/GetDataReport";
        public const string GET_REPORT_FILE = "/VacomClient/GetReportFile?type={0}&fileName={1}&lang={2}";
        public const string GET_INFO_REPORT = "/VacomClient/GetInfoReport?id={0}";
        public const string GET_BHT_DELE = "/VacomClient/GetBhtDeleReport?dvcs={0}";
        public const string GET_VERSION = "/VacomClient/CheckVersion";
        public const string GET_FILE_DATA_VERSION = "/VacomClient/DowloadVersionUpdate";
        public const string HOST_CHECK_VERSION = "/VacomClient/DowloadVersionUpdate";
        public const string GET_AUTOSCAN_SETTINGS = "/VacomClient/RequestsPerSecond";
        public const string GET_INFO_COLUMN_REPORT = "/VacomClient/GetInfoColumnReport?id={0}";
        public const string GET_LANGUAGE = "/VacomClient/Getlanguage?lang={0}";
        public const string IMPORT_TAX_DATA = "/TaxDepartment/ImportData";
        public const string IMPORT_TAX_JSON_DATA = "/TaxDepartment/ImportJsonData";
        public const string IMPORT_TAX_JSON_DATA_QUEUE = "/TaxDepartment/ImportJsonDataQueue";
        public const string IMPORT_TAX_DECLARATION = "/TaxDepartment/ImportTaxDeclaration";
        /* IMPORT KIOTVIET */
        public const string IMPORT_KIOT_CUSTOMER_JSON_DATA = "/Kiot/Customer/ImportJsonData";
        public const string IMPORT_KIOT_PRODUCT_JSON_DATA = "/Kiot/Product/ImportJsonData";
        public const string IMPORT_KIOT_UNIT_JSON_DATA = "/Kiot/Unit/ImportJsonData";
        public const string IMPORT_KIOT_INVOICE_JSON_DATA = "/Kiot/Invoice/ImportJsonData";

        /* VACOM MART URL */
        public const string VACOM_MART_IMPORT_TAX_JSON_DATA = "/api/app/tax-department/import-tax-department-data";

        /* MINVOICE URL */
        // Tra tên công ty theo MST (kể cả đuôi chi nhánh): trả { ten_cty, ... } hoặc { error }.
        public const string HELP_TAX_AUTOSCAN = "https://hotrovacom.tawk.help/article/huongdankeohoadontudong";
        public const string MINVOICE_SEARCH_TAX_CODE = "https://mst.minvoice.com.vn/api/System/SearchTaxCodeV2?tax=";
        public const string MINVOICE_HOST = "https://qlhd.minvoice.com.vn";
        public const string MINVOICE_API_LOGIN = MINVOICE_HOST + "/api/users/login";
        public const string MINVOICE_API_TOKEN = MINVOICE_HOST + "/api/users/api_tokens?lazyLoadEvent=%7B%22first%22:0,%22rows%22:20,%22page%22:1,%22sortField%22:null,%22sortOrder%22:null,%22filters%22:%7B%7D%7D";
        public const string MINVOICE_API_QUERY_INVOICE = MINVOICE_HOST + "/api/qlhd-api/invoices?size=15";
        public const string MINVOICE_API_GET_XML = MINVOICE_HOST + "/api/qlhd-api/invoices/{0}/download/invoice.xml";
        public const string MINVOICE_API_GET_INFO = MINVOICE_HOST + "/api/invoices/{0}/invoice-info";

        /* GET DATA MINVOICE URL */
        public const string GET_DATA_MINVOICE_API_LOGIN = "/Account/Login";
        public const string GET_DATA_MINVOICE_API_GET_INVOICES = "/InvoiceApi78/GetInvoices";
        public const string GET_DATA_MINVOICE_API_GET_INFO_INVOICE = "/InvoiceApi78/GetInfoInvoice?id={0}";

        /* GET DATA TAX DECLARATION URL */
        public const string GET_DATA_TAXDECLARATION_HOST = "https://thuedientu.gdt.gov.vn";

        /* SaveInvoice URL */
        public const string SAVEINVOICE_HOST = "https://login.saveinvoice.vn/api";
        public const string SAVEINVOICE_API_LOGIN = SAVEINVOICE_HOST + "/users/api-token";
        public const string SAVEINVOICE_API_EXTERNAL_ACCOUNTS = SAVEINVOICE_HOST + "/external_accounts?lazyLoadEvent={\"rows\":\"20\"}";
        public const string SAVEINVOICE_API_PURCHASE = SAVEINVOICE_HOST + "/invoices/account/{0}/type/purchase";
        public const string SAVEINVOICE_API_SOLD = SAVEINVOICE_HOST + "/invoices/account/{0}/type/sold";
        public const string SAVEINVOICE_API_GET_XML = SAVEINVOICE_HOST + "/invoices/{0}/download/xml";

        /* Bkav URL */
        public const string BKAV_GET_INVOICE = "https://ws.ehoadon.vn/WSPublicEHoaDon.asmx";

        /*Viettel URL*/
        public const string VIETTEL_HOST = "https://api-vinvoice.viettel.vn/services/einvoiceapplication/api";
        public const string VIETTEL_API_LOGIN = "https://api-vinvoice.viettel.vn/auth/login";
        public const string VIETTEL_API_GET_INVOICES_BY_TRANSACTION_UUID = VIETTEL_HOST + "/InvoiceAPI/InvoiceWS/searchInvoiceByTransactionUuid";
        public const string VIETTEL_API_GET_INVOICES_ALL = VIETTEL_HOST + "/InvoiceAPI/InvoiceUtilsWS/getInvoicesAll/{0}";

        public const string KIOTVIET_HOST = "https://api-man1.kiotviet.vn";
        public const string KIOTVIET_API_AUTH = KIOTVIET_HOST + "/api/account/login?quan-ly=true";
        public const string KIOTVIET_API_SEND_OTP = KIOTVIET_HOST + "/api/verify/sendOTP";
        public const string KIOTVIET_API_VERIFY_OTP = KIOTVIET_HOST + "/api/verify";
        public const string KIOTVIET_API_CATEGORIES = KIOTVIET_HOST + "/api/categories";
        public const string KIOTVIET_API_CATEGORY_BY_ID = KIOTVIET_HOST + "/api/categories/{0}";
        public const string KIOTVIET_API_PRODUCTS = KIOTVIET_HOST + "/api/branchs/{0}/products";
        public const string KIOTVIET_API_CUSTOMERS = KIOTVIET_HOST + "/api/customers";
        public const string KIOTVIET_API_INVOICES = KIOTVIET_HOST + "/api/invoices/list";
        public const string KIOTVIET_API_INVOICE_DETAILS = KIOTVIET_HOST + "/api/invoices/{0}/details"
            + "?format=json&ForSale=true&Includes=ProductCode&Includes=ProductName&Includes=ProductSName"
            + "&Includes=SubTotal&Includes=Product";
    }
}
