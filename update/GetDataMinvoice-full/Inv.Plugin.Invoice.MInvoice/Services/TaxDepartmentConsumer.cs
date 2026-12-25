using Inv.Core.Domain.Tasks;
using Inv.Core.Infrastructure;
using Inv.Services.FileManager;
using Inv.Services.Queues.Consumers;
using Newtonsoft.Json.Linq;
using RabbitMQ.Client;
using System;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace Inv.Plugin.Invoice.MInvoice.Services
{
    /// <summary>
    /// Consumer xử lý job "Nhận hoá đơn JSON từ CQT" (TaxDepartment/ImportJsonData).
    /// Dữ liệu hoá đơn được producer upload lên SeaweedFS; job chỉ mang fid + orgCode.
    /// </summary>
    public class TaxDepartmentConsumer : JobBasicConsumer
    {
        public const string QUEUE_NAME = "queue.tax.import.json";
        public const string JOB_CODE = "TAX_IMPORT_JSON";
        public const string JOB_NAME = "Nhận hóa đơn từ cơ quan thuế";

        protected override string QueueName => QUEUE_NAME;

        // Nội dung job lấy từ chính message (không đọc lại ScheduleTask.Sql), vì ScheduleTask
        // dùng chung 1 dòng cho mỗi DVCS: request sau có thể ghi đè Sql trước khi job trước chạy.
        // Consumer chạy prefetch = 1 nên tại một thời điểm chỉ có một message.
        private string _messageSql;

        public TaxDepartmentConsumer(IModel channel, ushort prefetchCount = 1)
                : base(channel, prefetchCount)
        {
        }

        protected override bool ProcessJob(ScheduleTask job, CancellationToken cancellationToken)
        {
            JObject obj = JObject.Parse(string.IsNullOrEmpty(_messageSql) ? job.Sql : _messageSql);
            string jobKey = this.GetJobKey(job.id);
            this.ImportJsonDataAsync(jobKey, obj, cancellationToken).GetAwaiter().GetResult();
            return true;
        }

        #region Privates
        private async Task ImportJsonDataAsync(string jobKey, JObject obj, CancellationToken cancellationToken)
        {
            var seaweedService = EngineContext.Current.Resolve<ISeaweedService>();
            string fid = obj["fid"]?.ToString();
            if (string.IsNullOrEmpty(fid))
                throw new Exception("Job không có fid của file dữ liệu");

            try
            {
                byte[] bytes = await seaweedService.DownloadFileAsync(fid, cancellationToken);
                if (bytes == null)
                    throw new Exception("Không tìm thấy file dữ liệu hóa đơn (fid " + fid + ")");

                JObject model = JObject.Parse(Encoding.UTF8.GetString(bytes));
                string orgCode = obj["orgCode"]?.ToString();

                // Chỉ ghi Redis khi % thay đổi (hoặc ở bước cuối), tránh ghi mỗi hoá đơn với lô lớn.
                int lastPercent = -1;
                Action<int, string> onProgress = (percent, description) =>
                {
                    if (percent == lastPercent && percent < 90) return;
                    lastPercent = percent;
                    this.UpdateProgress(jobKey, percent, description);
                };

                var taxDepartmentService = EngineContext.Current.Resolve<ITaxDepartmentService>();
                await taxDepartmentService.ImportJsonDataForOrg(model, orgCode, onProgress);
            }
            finally
            {
                try
                {
                    await seaweedService.DeleteFileAsync(fid, CancellationToken.None);
                }
                catch (Exception)
                {
                    // File trên SeaweedFS có TTL 1 ngày, xoá không được thì để tự hết hạn.
                }
            }
        }
        #endregion
    }
}
