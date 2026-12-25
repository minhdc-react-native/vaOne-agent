using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading;
using System.Web.Hosting;

namespace Inv.Plugin.Invoice.MInvoice.Services
{
    /// <summary>
    /// Ghi log cho luồng nhận hoá đơn qua hàng đợi vào log chung của site (~/App_Data/ErrorLog.txt),
    /// cùng định dạng với log lỗi của Inv.Services. Ghi log lỗi không bao giờ ném ngoại lệ.
    /// </summary>
    internal static class TaxDepartmentLog
    {
        private const string LOG_PATH = "~/App_Data/ErrorLog.txt";
        private static readonly object FileLock = new object();
        private static readonly CultureInfo LogCulture = CultureInfo.GetCultureInfo("en-US");

        public static void Info(string message) => Write("INFO", message, null);
        public static void Warning(string message, Exception ex = null) => Write("WARN", message, ex);
        public static void Error(string message, Exception ex = null) => Write("ERROR", message, ex);

        private static void Write(string level, string message, Exception ex)
        {
            try
            {
                string entry = BuildEntry(level, message, ex);
                if (level == "ERROR") Trace.TraceError(entry);
                else if (level == "WARN") Trace.TraceWarning(entry);
                else Trace.TraceInformation(entry);

                string path = HostingEnvironment.MapPath(LOG_PATH);
                if (string.IsNullOrEmpty(path)) return;
                byte[] bytes = Encoding.UTF8.GetBytes(entry);

                // Inv.Services cũng ghi vào file này (với lock riêng của nó): mở FileShare.ReadWrite
                // và thử lại vài lần nếu file đang bị giữ.
                lock (FileLock)
                {
                    for (int attempt = 1; ; attempt++)
                    {
                        try
                        {
                            using (var fs = new FileStream(path, FileMode.Append, FileAccess.Write, FileShare.ReadWrite))
                            {
                                fs.Write(bytes, 0, bytes.Length);
                            }
                            return;
                        }
                        catch (IOException) when (attempt < 5)
                        {
                            Thread.Sleep(50 * attempt);
                        }
                    }
                }
            }
            catch (Exception)
            {
                // Không để lỗi ghi log làm hỏng request/consumer.
            }
        }

        // Cùng định dạng với ErrorLog.txt hiện có, thêm dòng "Message:" để biết ngữ cảnh.
        private static string BuildEntry(string level, string message, Exception ex)
        {
            var sb = new StringBuilder();
            sb.AppendLine(string.Format("********** {0} **********", DateTime.Now.ToString(LogCulture)));
            sb.AppendLine(string.Format("Message: [{0}] {1}", level, message));
            if (ex != null)
            {
                Exception inner = ex.InnerException;
                if (inner != null)
                {
                    sb.AppendLine("Inner Exception Type: " + inner.GetType());
                    sb.AppendLine("Inner Exception: " + inner.Message);
                    sb.AppendLine("Inner Source: " + inner.Source);
                    if (inner.StackTrace != null)
                    {
                        sb.AppendLine("Inner Stack Trace: ");
                        sb.AppendLine(inner.StackTrace);
                    }
                }
                sb.AppendLine("Exception Type: " + ex.GetType());
                sb.AppendLine("Exception: " + ex.Message);
                sb.AppendLine("Source: " + ex.Source);
                sb.AppendLine("Stack Trace: ");
                if (ex.StackTrace != null) sb.AppendLine(ex.StackTrace);
            }
            sb.AppendLine();
            return sb.ToString();
        }
    }
}
