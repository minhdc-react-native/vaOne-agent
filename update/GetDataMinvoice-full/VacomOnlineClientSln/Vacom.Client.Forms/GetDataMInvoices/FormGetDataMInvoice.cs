using Microsoft.AspNet.SignalR;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Net;
using System.Threading.Tasks;
using System.Windows.Forms;
using Vacom.Client.Services.ImportTaxDatas;

namespace Vacom.Client.Forms.TaxDepartments
{
    public partial class FormGetDataMInvoice : Form
    {
        private int totalInvoice;
        private JArray _data;
        private string _state;
        private string _commandName;
        private JObject _parameter;
        private string _message;
        private int _outOrIn;
        private int start = 0;
        private int count = 25;
        private IReceiveInvoice _receiveInvoice;
        private GetDataMinvoiceService _getDataMinvoiceService;
        private bool _resultSent;
        private bool _allowClose;
        public string FolderPath { get; set; }
        public FormGetDataMInvoice()
        {
            InitializeComponent();
        }

        public FormGetDataMInvoice(string message, string commandName)
        {
            InitializeComponent();
            _commandName = commandName;
            _parameter = JObject.Parse(message ?? "");
            if (!(_parameter["data"] is JObject))
                throw new ArgumentException("Message không chứa data hợp lệ.");
            _message = message;
            _getDataMinvoiceService = new GetDataMinvoiceService(_message, _commandName);
            Init();
        }

        private void Init()
        {
            this.progressBar1.Minimum = 0;
            this.progressBar1.Value = 0;
        }
        private void bgwImport_DoWork(object sender, DoWorkEventArgs e)
        {
            BackgroundWorker worker = sender as BackgroundWorker;
            JObject model = (JObject)this._parameter["data"];
            DateTime fromDate = Convert.ToDateTime(model["fromDate"].ToString());
            DateTime toDate = Convert.ToDateTime(model["toDate"].ToString());
            DateTime currentDate = fromDate;
            JArray totalArray = new JArray(); 
            while (currentDate <= toDate)
            {
                if (worker.CancellationPending == true)
                {
                    e.Cancel = true;
                    break;
                }
                this.ChangeDate(string.Format("{0:dd/MM/yyyy}", currentDate));
                this.ChangeTotal("");
                this.ChangeStatus("");
                start = 0;
                int ord = 0;

                var array = new JArray();
                int total = this._getDataMinvoiceService.GetTotal(currentDate, currentDate);
                this.ChangeTotalProgressBar(total);
                this.ChangeTotal(total.ToString());
                while (start < total)
                {
                    if (worker.CancellationPending == true)
                    {
                        e.Cancel = true;
                        break;
                    }
                    array = this._getDataMinvoiceService.GetData(currentDate, currentDate, start, count);
                    if (array == null || array.Count == 0)
                    {
                        throw new InvalidOperationException(
                            $"MInvoice không trả dữ liệu tại vị trí {start}, trong khi tổng số là {total}.");
                    }

                    if (array.Count > 0)
                    {
                        JArray postData = new JArray();
                        for (int i = 0; i < array.Count; i++)
                        {
                            if (worker.CancellationPending)
                            {
                                e.Cancel = true;
                                return;
                            }

                            var item = (JObject)array[i];
                            if (item["is_success"]?.ToString() == "1")
                            {
                                JObject itemMap;
                                try
                                {
                                    itemMap = this._getDataMinvoiceService.MapItemData(item);
                                }
                                catch (Exception ex)
                                {
                                    this.SetError(
                                        "Không thể chuyển đổi hóa đơn " +
                                        (item["inv_invoiceNumber"]?.ToString() ?? "không xác định") +
                                        ": " + ex.Message);
                                    ord++;
                                    continue;
                                }

                                string invoiceSeries = itemMap["khhdon"]?.ToString() ?? "";
                                string invoiceModel = itemMap["mhdon"]?.ToString() ?? "";
                                if (invoiceSeries.Length >= 4 && invoiceSeries[3] == 'M')
                                {
                                    itemMap["invoiceType"] = 4;
                                }
                                else
                                {
                                    itemMap["invoiceType"] = 2;
                                }
                                if (invoiceSeries.StartsWith("K") ||
                                    (!string.IsNullOrEmpty(invoiceModel) && invoiceSeries.StartsWith("C")))
                                {
                                    string status = string.Format("Đang tải hóa đơn ký hiệu:{0} - số hóa đơn:{1}...",
                                                invoiceSeries, itemMap["shdon"]?.ToString());
                                    this.ChangeStatus(status);
                                    JObject obj = new JObject();
                                    obj = itemMap;
                                    obj.Add("xml", null);
                                    obj.Add("CheckType", "MInvoice");
                                    postData.Add(obj);
                                }
                            }
                            else
                            {
                                this.SetError("Không lưu hoá đơn: " +
                                    (item["inv_invoiceNumber"]?.ToString() ?? "") + " - " +
                                    (item["inv_invoiceSeries"]?.ToString() ?? "") +
                                    " vì chưa ký!");
                            }
                            ord++;
                        }

                        bool isPosted = this.PostData(postData);
                        worker.ReportProgress(ord);
                        if (!isPosted)
                        {
                            // Keep the failure result, but continue with the remaining pages and dates.
                            e.Result = false;
                        }
                    }
                    start += array.Count;
                }
                currentDate = currentDate.AddDays(1);
            }            
        }

        private void bgwImport_ProgressChanged(object sender, ProgressChangedEventArgs e)
        {
            int count = Convert.ToInt32(e.ProgressPercentage.ToString());
            this.IncrementProgressBar(count);
        }

        private async void bgwImport_RunWorkerCompleted(object sender, RunWorkerCompletedEventArgs e)
        {
            bool cancelled = e.Cancelled;
            bool ok = !cancelled && e.Error == null && !(e.Result is bool && !(bool)e.Result);
            string errorMessage = null;

            if (cancelled)
            {
                errorMessage = "Người dùng đã hủy thao tác lấy dữ liệu MInvoice.";
                this.ChangeStatus("Đã hủy thao tác");
            }
            else if (e.Error != null)
            {
                errorMessage = GetErrorMessage(e.Error);
                this.SetError(errorMessage);
                this.ChangeStatus("Thực hiện không thành công");
                MessageBox.Show(this, errorMessage, "Lỗi lấy dữ liệu MInvoice",
                    MessageBoxButtons.OK, MessageBoxIcon.Error);
            }
            else if (!ok)
            {
                errorMessage = "Có dữ liệu MInvoice không thể lưu vào hệ thống.";
                this.ChangeStatus("Có hóa đơn lưu không thành công");
            }
            else
            {
                this.ChangeStatus("Đã thực hiện xong");
            }

            try
            {
                await PublishResultAsync(ok, errorMessage, cancelled);
            }
            catch (Exception ex)
            {
                MessageBox.Show(this,
                    "Không thể gửi kết quả về website.\r\nChi tiết: " + ex.Message,
                    "Lỗi kết nối website", MessageBoxButtons.OK, MessageBoxIcon.Error);
            }

            btnCancel.Text = "Đóng";
        }

        private void btnCancel_Click(object sender, EventArgs e)
        {
            if (btnCancel.Text == "Đóng")
            {
                _allowClose = true;
                this.Close();
                return;
            }

            if (bgwImport.WorkerSupportsCancellation == true)
            {
                // Cancel the asynchronous operation.
                bgwImport.CancelAsync();
                btnCancel.Enabled = false;
                btnCancel.Text = "Đang hủy...";
            }
        }

        protected override void OnShown(EventArgs e)
        {
            base.OnShown(e);
            this.Activate();
            bgwImport.RunWorkerAsync();
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            if (!_allowClose && bgwImport.IsBusy)
            {
                bgwImport.CancelAsync();
                btnCancel.Enabled = false;
                btnCancel.Text = "Đang hủy...";
                e.Cancel = true;
            }

            base.OnFormClosing(e);
        }

        private bool PostData(JArray array)
        {
            if (array.Count == 0) return true;
            this.ChangeStatus("Đang lưu hóa đơn...");
            // Số lượng hoá đơn mỗi lần lưu
            int batchSize = 100;
            // Chia array thành các phần nhỏ mỗi lần lưu 100 hoá đơn
            List<JArray> batches = SplitArrayIntoBatches(array, batchSize);
            bool succeeded = true;
            // Lưu hoá đơn mỗi lần 100 hoá đơn
            for (int i = 0; i < batches.Count; i++)
            {
                try
                {
                    JObject obj = new JObject();
                    obj.Add("data", batches[i]);
                    this._getDataMinvoiceService.Import(obj);
                }
                catch (WebException ex)
                {
                    succeeded = false;
                    string error = ex.Message;
                    HttpWebResponse response = ex.Response as HttpWebResponse;
                    if (response != null)
                    {
                        StreamReader streamReader = new StreamReader(response.GetResponseStream(), true);
                        error = streamReader.ReadToEnd();
                    }

                    this.SetError("Lưu hóa đơn lỗi: " + error);
                }
                catch (Exception ex)
                {
                    succeeded = false;
                    string error = string.Format("Lưu hóa đơn lỗi: {0}", ex.Message);
                    this.SetError(error);
                }
            }
            return succeeded;
        }

        private async Task PublishResultAsync(bool ok, string errorMessage, bool cancelled)
        {
            if (_resultSent)
                return;

            var result = new JObject
            {
                ["commandName"] = _commandName,
                ["data"] = _parameter["data"],
                ["ok"] = ok
            };
            if (!string.IsNullOrWhiteSpace(errorMessage))
                result["errMessage"] = errorMessage;
            if (cancelled)
                result["cancelled"] = true;

            Exception lastError = null;
            for (int attempt = 1; attempt <= 3; attempt++)
            {
                try
                {
                    IHubContext context = GlobalHost.ConnectionManager.GetHubContext("CommandHub");
                    await context.Clients.All.postResultCommand(result.ToString());
                    _resultSent = true;
                    return;
                }
                catch (Exception ex)
                {
                    lastError = ex;
                    if (attempt < 3)
                        await Task.Delay(500 * attempt);
                }
            }

            throw new InvalidOperationException(
                "Không thể phát kết quả nhận hóa đơn tới website sau 3 lần thử.", lastError);
        }

        private static string GetErrorMessage(Exception exception)
        {
            Exception current = exception;
            while (current != null)
            {
                var webException = current as WebException;
                if (webException != null)
                {
                    string detail = webException.Message;
                    if (webException.Response != null)
                    {
                        try
                        {
                            using (var stream = webException.Response.GetResponseStream())
                            using (var reader = new StreamReader(stream))
                                detail = reader.ReadToEnd();
                        }
                        catch (Exception)
                        {
                            // Giữ lại message gốc nếu response không đọc được.
                        }
                    }
                    return "Không thể kết nối MInvoice: " + detail;
                }
                current = current.InnerException;
            }

            return exception.GetBaseException().Message;
        }

        //private bool PostData(JArray array)
        //{
        //    if (array.Count == 0) return true;
        //    JObject obj = new JObject();
        //    obj.Add("data", array);
        //    this.ChangeStatus("Đang lưu hóa đơn...");
        //    try
        //    {
        //        this._getDataMinvoiceService.Import(obj);
        //        return true;
        //    }
        //    catch (WebException ex)
        //    {
        //        string error = ex.Message;
        //        HttpWebResponse response = ex.Response as HttpWebResponse;
        //        if (response != null)
        //        {
        //            StreamReader streamReader = new StreamReader(response.GetResponseStream(), true);
        //            error = streamReader.ReadToEnd();
        //        }                
                
        //        this.SetError("Lưu hóa đơn lỗi: " + error);
        //    }
        //    catch (Exception ex)
        //    {
        //        string error = string.Format("Lưu hóa đơn lỗi: {0}", ex.Message);
        //        this.SetError(error);
        //    }
        //    return false;
        //}  

        private void ChangeStatus(string text)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new MethodInvoker(() =>
                {
                    lblStatus.Text = text;
                }));
                return;
            }
            lblStatus.Text = text;
        }

        private void ChangeTotal(string text)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new MethodInvoker(() =>
                {
                    lblTotal.Text = text;
                }));
                return;
            }
            lblTotal.Text = text;
        }

        private void ChangeDate(string text)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new MethodInvoker(() =>
                {
                    lblDate.Text = text;
                }));
                return;
            }
            lblDate.Text = text;
        }

        private void IncrementProgressBar(int count)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new MethodInvoker(() =>
                {
                    this.progressBar1.Value = count > this.progressBar1.Maximum ? this.progressBar1.Maximum : count;
                }));
                return;
            }
            this.progressBar1.Value = count > this.progressBar1.Maximum ? this.progressBar1.Maximum : count;
        }

        private void ChangeTotalProgressBar(int count)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new MethodInvoker(() =>
                {
                    this.progressBar1.Maximum = count;
                }));
                return;
            }
            this.progressBar1.Maximum = count;
        }

        private void ProcessError(string prefix,Exception ex)
        {
            if (ex is WebException)
            {
                WebException exception = ex as WebException;
                string error = exception.Message;
                HttpWebResponse response = exception.Response as HttpWebResponse;
                if (response != null)
                {
                    StreamReader streamReader = new StreamReader(response.GetResponseStream(), true);
                    error = streamReader.ReadToEnd();
                }
                
                this.SetError(prefix+ ": " + error);
            }
            else
            {
                string error = string.Format(prefix + ": {0}", ex.Message);
                this.SetError(error);
            }            
        }

        private List<JArray> SplitArrayIntoBatches(JArray array, int batchSize)
        {
            List<JArray> batches = new List<JArray>();

            for (int i = 0; i < array.Count; i += batchSize)
            {
                int count = Math.Min(batchSize, array.Count - i);
                JArray batch = new JArray();
                for (int j = 0; j < count; j++)
                {
                    batch.Add(array[i + j]);
                }
                batches.Add(batch);
            }

            return batches;
        }

        private void SetError(string msg)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new MethodInvoker(() =>
                {
                    txtError.Text += msg + "\r\n\r\n";
                    txtError.SelectionStart = txtError.Text.Length;
                    txtError.ScrollToCaret();
                }));
                return;
            }
            txtError.Text += msg + "\r\n\r\n";
            txtError.SelectionStart = txtError.Text.Length;
            txtError.ScrollToCaret();
        }
        private void SaveFile(byte[] bytes, JObject item,DateTime currentDate)
        {
            if (bytes == null) return;
            if (string.IsNullOrWhiteSpace(this.FolderPath)) return;

            string mst = item["nbmst"].ToString();
            string khhdon = item["khhdon"].ToString();
            string shdon = item["shdon"].ToString();
            string khmshdon = item["khmshdon"].ToString();

            try
            {
                string fileName = khhdon + "-" + shdon + ".xml";
                string date = string.Format("{0:yyyyMMdd}", currentDate);
                string folderPath = Path.Combine(this.FolderPath, mst, khhdon, date);
                if (!Directory.Exists(folderPath))
                {
                    Directory.CreateDirectory(folderPath);
                }
                string filePath = Path.Combine(folderPath, fileName);
                if (!File.Exists(filePath))
                {
                    File.WriteAllBytes(filePath, bytes);
                }
            }
            catch(Exception ex)
            {
                string error = string.Format("Lưu File lỗi: {0}", ex.Message);
                this.SetError(error);
            }
            
        }
    }
}
