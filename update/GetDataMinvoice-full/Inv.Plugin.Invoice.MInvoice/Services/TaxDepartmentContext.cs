using Inv.Core;
using Inv.Core.Infrastructure;
using System;
using System.Runtime.Remoting.Messaging;

namespace Inv.Plugin.Invoice.MInvoice.Services
{
    /// <summary>
    /// Cho phép chạy nghiệp vụ hoá đơn CQT ngoài HTTP request (consumer RabbitMQ).
    /// IWebHelper đọc DVCS từ header Authorization của request; trong consumer không có
    /// HttpContext nên DVCS được gán tạm qua <see cref="Use"/> (lấy từ ScheduleTask).
    /// </summary>
    public static class TaxDepartmentContext
    {
        private const string DVCS_KEY = "Inv.Plugin.Invoice.MInvoice.TaxDepartment.Dvcs";

        /// <summary>DVCS hiện tại: giá trị đã gán qua <see cref="Use"/>, nếu không có thì lấy từ request.</summary>
        public static string GetDvcs()
        {
            string dvcs = CallContext.LogicalGetData(DVCS_KEY) as string;
            if (dvcs != null) return dvcs;
            return EngineContext.Current.Resolve<IWebHelper>().GetDvcs();
        }

        /// <summary>Gán DVCS cho luồng xử lý hiện tại (kể cả các lệnh await bên trong). Dispose để huỷ.</summary>
        public static IDisposable Use(string dvcs)
        {
            object previous = CallContext.LogicalGetData(DVCS_KEY);
            CallContext.LogicalSetData(DVCS_KEY, dvcs);
            return new Restore(previous);
        }

        private sealed class Restore : IDisposable
        {
            private readonly object _previous;
            private bool _disposed;
            public Restore(object previous) { _previous = previous; }
            public void Dispose()
            {
                if (_disposed) return;
                _disposed = true;
                if (_previous == null) CallContext.FreeNamedDataSlot(DVCS_KEY);
                else CallContext.LogicalSetData(DVCS_KEY, _previous);
            }
        }
    }
}
