using Inv.Core.Configuration;
using Inv.Core.Infrastructure;
using RabbitMQ.Client;
using System;
using System.Configuration;
using System.Diagnostics;

namespace Inv.Plugin.Invoice.MInvoice.Services
{
    /// <summary>
    /// Khởi chạy <see cref="TaxDepartmentConsumer"/>. RabbitMQStartupTask của Inv.Services chỉ
    /// quét consumer trong assembly Inv.Services nên consumer của plugin phải tự khởi chạy ở đây.
    /// </summary>
    public class TaxDepartmentQueueStartupTask : IStartupTask
    {
        private static readonly object SyncRoot = new object();
        private static IConnection _connection;
        private static TaxDepartmentConsumer _consumer;

        // Chạy sau RabbitMQStartupTask (Order = 2).
        public int Order => 3;

        public void Execute()
        {
            try
            {
                if (!EngineContext.Current.Resolve<NopConfig>().RabbitMQEnabled)
                {
                    TaxDepartmentLog.Warning("TaxDepartmentQueueStartupTask: RabbitMQ chưa bật, không khởi chạy consumer "
                        + TaxDepartmentConsumer.QUEUE_NAME);
                    return;
                }

                string host = ConfigurationManager.AppSettings["RABBIT_HOST"];
                if (string.IsNullOrEmpty(host))
                {
                    TaxDepartmentLog.Error("TaxDepartmentQueueStartupTask: thiếu appSetting RABBIT_HOST, không khởi chạy consumer "
                        + TaxDepartmentConsumer.QUEUE_NAME + ". Job " + TaxDepartmentConsumer.JOB_CODE
                        + " sẽ nằm ở trạng thái chờ và các request sau bị từ chối \"Tiến trình này đang chạy\".");
                    return;
                }

                lock (SyncRoot)
                {
                    if (_consumer != null) return;

                    var factory = new ConnectionFactory
                    {
                        HostName = host,
                        UserName = ConfigurationManager.AppSettings["RABBIT_USER"] ?? "guest",
                        Password = ConfigurationManager.AppSettings["RABBIT_PASS"] ?? "guest",
                        AutomaticRecoveryEnabled = true
                    };
                    int port;
                    if (int.TryParse(ConfigurationManager.AppSettings["RABBIT_PORT"], out port))
                        factory.Port = port;

                    _connection = factory.CreateConnection();
                    _consumer = new TaxDepartmentConsumer(_connection.CreateModel(), 1);
                    _consumer.Start();
                    TaxDepartmentLog.Info("TaxDepartmentQueueStartupTask: đã khởi chạy consumer "
                        + TaxDepartmentConsumer.QUEUE_NAME + " (RabbitMQ " + host + ":" + factory.Port + ")");
                }
            }
            catch (Exception ex)
            {
                // Không làm hỏng khởi động site nếu RabbitMQ chưa sẵn sàng.
                TaxDepartmentLog.Error("TaxDepartmentQueueStartupTask: không khởi chạy được consumer "
                    + TaxDepartmentConsumer.QUEUE_NAME, ex);
            }
        }
    }
}
