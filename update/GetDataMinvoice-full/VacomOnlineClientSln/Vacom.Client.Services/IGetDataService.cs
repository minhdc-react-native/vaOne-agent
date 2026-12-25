using System;
using System.Collections.Generic;
using System.Threading.Tasks;
using Newtonsoft.Json.Linq;

namespace Vacom.Client.Services
{
  /// <summary>
  /// Result from GetPageAsync containing items and pagination info
  /// </summary>
  public class DataPageResult
  {
    public JArray Items { get; set; }
    public bool HasMore { get; set; }
    public int TotalCount { get; set; } = -1;
  }

  /// <summary>
  /// Common interface for all GetData services (invoices, products, etc.)
  /// </summary>
  public interface IGetDataService
  {
    /// <summary>Provider name for display (e.g., "Bkav", "Viettel", "KiotViet")</summary>
    string ProviderName { get; }

    /// <summary>Data type name for display (e.g., "hóa đơn", "hàng hoá")</summary>
    string DataTypeName { get; }

    /// <summary>Initialize connection (login/auth if needed)</summary>
    Task<bool> InitializeAsync();

    /// <summary>Get a page of data</summary>
    Task<DataPageResult> GetPageAsync(DateTime fromDate, DateTime toDate, int page);

    /// <summary>Map provider-specific item to Vacom format</summary>
    JObject MapToVacom(JObject item);

    /// <summary>Check if item should be included (filter logic)</summary>
    bool ShouldInclude(JObject item);

    /// <summary>Get display name for status (e.g., invoice serial/number)</summary>
    string GetItemDisplayName(JObject item);

    /// <summary>Import data to Vacom API</summary>
    void Import(JObject postData);
  }

  /// <summary>Phiên đăng nhập đang chờ OTP (2FA) của nhà cung cấp.</summary>
  public interface IOtpLogin
  {
    /// <summary>Kênh nhận OTP ("phone", "email"); rỗng = để nhà cung cấp tự chọn.</summary>
    IList<string> OtpChannels { get; }

    /// <summary>Gửi OTP, trả thông báo của nhà cung cấp; ném lỗi nếu gửi thất bại.</summary>
    Task<string> SendOtpAsync(string channel, bool isResend);

    /// <summary>Xác thực OTP; ném lỗi nếu sai.</summary>
    Task VerifyOtpAsync(string otp);
  }

  /// <summary>Service có đăng nhập 2FA: form hỏi OTP qua OtpPrompt và trả key thiết bị mới về web.</summary>
  public interface IOtpGetDataService
  {
    /// <summary>Gọi từ luồng nền khi cần OTP; trả false nếu người dùng huỷ.</summary>
    Func<IOtpLogin, bool> OtpPrompt { get; set; }

    /// <summary>Key thiết bị do plugin tự sinh và đã xác thực OTP; null nếu không có key mới.</summary>
    string NewFingerPrintKey { get; }
  }
}
