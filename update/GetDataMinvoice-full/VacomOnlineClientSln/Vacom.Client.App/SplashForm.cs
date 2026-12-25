using Microsoft.AspNet.SignalR;
using Microsoft.AspNet.SignalR.Client;
using Microsoft.AspNet.SignalR.Messaging;
using Microsoft.Owin.Hosting;
using Newtonsoft.Json.Linq;
using PdfSignTool;
using System;
using System.ComponentModel;
using System.Configuration;
using System.Data;
using System.Data.SQLite;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Net;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Forms;
using Vacom.Client.Core.Constant;
using Vacom.Client.Core.Utils;
using Vacom.Client.Forms;
using Vacom.Client.Forms.Crms;
using Vacom.Client.Forms.TaxDepartments;
using Vacom.Client.Forms.TaxDepartments.AutoScan;
using Vacom.Client.Forms.Vouchers;
using Vacom.Client.Services.Crm;
using Vacom.Client.Services.TaxAutoScan;
using Vacom.Client.Services.ImportTaxDatas;
using Vacom.Client.Services.Printings;
using Vacom.Client.Services.GetDataBkav;
using Vacom.Client.Services.GetDataViettel;
using Vacom.Client.Services.GetDataVietInvoice;
using Vacom.Client.Forms.GetData;
using Vacom.Client.Services.GetDataKiotViet;
using Vacom.Client.Web;

namespace Vacom.Client.App
{
    public partial class SplashForm : Form
    {
        private IDisposable server;
        private HubConnection _signalRConnection;
        private IHubProxy _hubProxy;
        private readonly CancellationTokenSource _shutdownTokenSource = new CancellationTokenSource();
        private readonly SemaphoreSlim _reconnectLock = new SemaphoreSlim(1, 1);
        private string Version = "";

        public SplashForm()
        {
            Version = GetVersion();
            VacomConstant.PLUGIN_VERSION = Version;
            InitializeComponent();
            this.Icon = Properties.Resources.icon;
            string pluginVersion = string.Format(LabelConstant.PLUGIN_VERSION, Version.Replace("\"", ""));
            SetStaus(pluginVersion);
            this.notifyIcon1.Text = "Vacom-Plugin " + Version;
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls12;
        }
        private void StartOwin()
        {
            SetStaus(LabelConstant.INIT_PLUGIN);
            try
            {
                server = WebApp.Start<Startup>(VacomConstant.URL_SIGNALR_HOST);
            }
            catch (Exception ex)
            {
                Trace.TraceError("Không thể khởi tạo OWIN: {0}", ex);
                throw new InvalidOperationException(
                    StartupErrorMessage.Create(ex, VacomConstant.URL_SIGNALR_HOST), ex);
            }
        }
        private void SetStaus(string msg)
        {
            if (lblStatus.InvokeRequired)
            {
                lblStatus.BeginInvoke((Action)(() =>
                {
                    lblStatus.Text = msg;
                }));
            }
            else
            {
                lblStatus.Text = msg;
            }
        }

        private void SetWindowHide(bool visible)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke((Action)(() =>
                {
                    this.Visible = !visible;
                }));
            }
            else
            {
                this.Visible = !visible;
            }
        }

        private void bgwInit_DoWork(object sender, DoWorkEventArgs e)
        {
            CheckUpdate();
            //EnsureLocalCertificateInstalled();
            StartOwin();
        }

        private void SplashForm_Load(object sender, EventArgs e)
        {
            bgwInit.RunWorkerAsync();
        }

        private async void bgwInit_RunWorkerCompleted(object sender, RunWorkerCompletedEventArgs e)
        {
            if (e.Error != null)
            {
                MessageBox.Show(
                    "Không thể khởi tạo plugin:\n" + e.Error.GetBaseException().Message,
                    "Lỗi khởi tạo",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error);
                return;
            }

            SetStaus("");
            SetWindowHide(true);
            await ConnectSignalrServerAsync();
            StartTaxAutoScanIfEnabled();
        }

        private void StartTaxAutoScanIfEnabled()
        {
            try
            {
                TaxAutoScanEngine.Instance.AuthFailed += OnTaxAutoScanAuthFailed;
                TaxAutoScanEngine.Instance.VaoAuthFailed += OnVaOnlineAuthFailed;
                var repository = new TaxAutoScanRepository();
                if (repository.GetEnabledAccounts().Count > 0 || repository.GetAutoPushAccounts().Count > 0)
                {
                    TaxAutoScanEngine.Instance.Start();
                }
            }
            catch
            {
                // Không chặn khởi động app nếu tính năng này lỗi.
            }
        }

        // Sai mật khẩu CQT: engine tự tắt để không bị khoá tài khoản. Báo cho người dùng biết.
        private void OnTaxAutoScanAuthFailed(string message)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new Action<string>(OnTaxAutoScanAuthFailed), message);
                return;
            }
            notifyIcon1.ShowBalloonTip(10000, "Kéo hoá đơn CQT đã tạm dừng", message, ToolTipIcon.Warning);
        }

        private void OnVaOnlineAuthFailed(string message)
        {
            if (this.InvokeRequired)
            {
                this.BeginInvoke(new Action<string>(OnVaOnlineAuthFailed), message);
                return;
            }
            notifyIcon1.ShowBalloonTip(10000, "Liên kết VaOnline bị lỗi",
                message + ". Mở VaOnline để tự cập nhật, hoặc vào Kéo hoá đơn CQT > tab Đồng bộ CQT - VaOnline bấm Xác nhận.",
                ToolTipIcon.Warning);
        }

        private void taxAutoScan_Click(object sender, EventArgs e)
        {
            Form form = Application.OpenForms[0];
            var frmConfig = new FormTaxAutoScanList();
            if (form.InvokeRequired)
            {
                var op = form.BeginInvoke((Action)(() =>
                {
                    frmConfig.ShowDialog();
                }));

                op.AsyncWaitHandle.WaitOne();
            }
            else
            {
                frmConfig.ShowDialog();
            }
        }

        private void CheckUpdate()
        {
            string versionNew = Version;
            Task.Run(() => TaxAutoScanEngine.Instance.RefreshRates());

            try
            {
                using (WebClient webClient = new WebClient())
                {
                    webClient.Encoding = Encoding.UTF8;
                    webClient.Headers.Add(HttpRequestHeader.ContentType, MimeType.APPLICATION_JSON);

                    string api = VacomConstant.URL_CHECK_VERSION + ApiUrl.GET_VERSION;
                    versionNew = webClient.DownloadString(api).Replace("\"", "");
                }
            }
            catch
            {
                return;
            }

            if (Version == versionNew)
                return;

            ShowUpdateDialog(versionNew);
        }
        private void ShowUpdateDialog(string versionNew)
        {
            var result = MessageBox.Show(
                $"Đã có phiên bản mới ({versionNew}).\n\nBạn có muốn cập nhật ngay không?",
                "Cập nhật phần mềm",
                MessageBoxButtons.OKCancel,
                MessageBoxIcon.Information
            );

            if (result == DialogResult.OK)
            {
                RunUpdaterAsAdmin();
            }
        }

        private void RunUpdaterAsAdmin()
        {
            string baseDir = AppDomain.CurrentDomain.BaseDirectory;
            string updaterExe = Path.Combine(baseDir, "Vacom.Client.PluginUpdate.exe");

            try
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = updaterExe,
                    WorkingDirectory = baseDir,
                    UseShellExecute = true,
                    Verb = "runas"
                });

                Environment.Exit(0);
            }
            catch (Win32Exception ex) when (ex.NativeErrorCode == 1223)
            {
                MessageBox.Show("Bạn đã từ chối quyền Administrator.");
            }
        }

        private string GetVersion()
        {
            using (SQLiteConnection c = new SQLiteConnection(VacomConstant.SQLITE_DATABASE_FILE))
            {
                string version = "";
                c.Open();
                string sql_check = "SELECT * FROM sqlite_master WHERE type = 'table' AND name = 'Versions'";
                using (SQLiteCommand cmd = new SQLiteCommand(sql_check, c))
                {
                    using (SQLiteDataReader rdr = cmd.ExecuteReader())
                    {
                        if (rdr.HasRows)
                        {
                            string sql = "SELECT * FROM Versions";
                            SQLiteCommand command_CheckVersion = new SQLiteCommand(sql, c);
                            var reader_CheckVersion = command_CheckVersion.ExecuteReader();
                            while (reader_CheckVersion.Read())
                            {
                                version = reader_CheckVersion["Version"].ToString();
                            }
                            return version.Replace("\"", "");
                        }
                        else
                        {
                            string sql = "CREATE TABLE IF NOT EXISTS Versions ([id] INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT, Version nvarchar(50))";
                            string sql_Insert = "INSERT INTO Versions(Version) VALUES('1.2.1')";
                            SQLiteCommand command_CreateTable = new SQLiteCommand(sql, c);
                            command_CreateTable.ExecuteNonQuery();
                            SQLiteCommand command_Insert = new SQLiteCommand(sql_Insert, c);
                            command_Insert.ExecuteNonQuery();
                            return "1.2.1";
                        }
                    }
                }
            }
        }
        private async Task ConnectSignalrServerAsync()
        {
            if (_signalRConnection != null)
                return;

            _signalRConnection = new HubConnection(VacomConstant.URL_SIGNALR_HOST);
            _signalRConnection.StateChanged += HubConnection_StateChanged;
            _hubProxy = _signalRConnection.CreateHubProxy("FormHub");

            _hubProxy.On<string, string>("PostFormCommand", (name, message) =>
            {
                ReceiveMessage(name, message);
            });

            try
            {
                //Connect to the server
                _signalRConnection.Start().Wait();
            }
            catch (Exception)
            {
                SetStaus("Mất kết nối, đang thử kết nối lại...");
                _ = ReconnectSignalrAsync(_shutdownTokenSource.Token);
            }
        }

        private void HubConnection_StateChanged(StateChange obj)
        {
            if (obj.NewState == Microsoft.AspNet.SignalR.Client.ConnectionState.Connected)
            {
                SetStaus("");
                return;
            }

            if (obj.NewState == Microsoft.AspNet.SignalR.Client.ConnectionState.Disconnected)
                _ = ReconnectSignalrAsync(_shutdownTokenSource.Token);
        }

        private async Task ReconnectSignalrAsync(CancellationToken cancellationToken)
        {
            if (!await _reconnectLock.WaitAsync(0))
                return;

            try
            {
                var retryDelay = TimeSpan.FromSeconds(2);

                while (!cancellationToken.IsCancellationRequested &&
                       _signalRConnection != null &&
                       _signalRConnection.State == Microsoft.AspNet.SignalR.Client.ConnectionState.Disconnected)
                {
                    try
                    {
                        SetStaus("Mất kết nối, đang thử kết nối lại...");
                        await _signalRConnection.Start();

                        if (_signalRConnection.State == Microsoft.AspNet.SignalR.Client.ConnectionState.Connected)
                        {
                            SetStaus("");
                            return;
                        }
                    }
                    catch (Exception)
                    {
                        // Lỗi tạm thời được xử lý bằng retry có backoff bên dưới.
                    }

                    await Task.Delay(retryDelay, cancellationToken);
                    retryDelay = TimeSpan.FromSeconds(Math.Min(retryDelay.TotalSeconds * 2, 30));
                }
            }
            catch (OperationCanceledException)
            {
                // Form đang đóng, không cần tiếp tục reconnect.
            }
            finally
            {
                _reconnectLock.Release();
            }
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            _shutdownTokenSource.Cancel();

            if (_signalRConnection != null)
            {
                _signalRConnection.StateChanged -= HubConnection_StateChanged;
                _signalRConnection.Dispose();
                _signalRConnection = null;
            }

            server?.Dispose();
            server = null;
            notifyIcon1.Visible = false;

            base.OnFormClosed(e);
        }
        private void ReceiveMessage(string commandName, string message)
        {
            TaxAutoScanEngine.Instance.RefreshVaoToken(message);
            ExecuteCommand(commandName, message, () => DispatchCommand(commandName, message));
        }

        private void ExecuteCommand(string commandName, string message, Action action, bool onUiThread = false)
        {
            try
            {
                if (IsDisposed || Disposing)
                    throw new InvalidOperationException("Plugin đang đóng, không thể xử lý lệnh.");

                if (onUiThread)
                {
                    if (!IsHandleCreated)
                        throw new InvalidOperationException("Giao diện plugin chưa sẵn sàng.");
                    if (InvokeRequired)
                    {
                        BeginInvoke((Action)(() => ExecuteCommand(commandName, message, action, true)));
                        return;
                    }
                }

                action();
            }
            catch (Exception ex)
            {
                Trace.TraceError("Command {0}: {1}", commandName, ex);
                var result = new JObject
                {
                    ["commandName"] = commandName,
                    ["ok"] = false,
                    ["errMessage"] = ex.Message
                };
                try
                {
                    var request = JObject.Parse(message);
                    if (request["data"] != null)
                        result["data"] = request["data"].DeepClone();
                }
                catch (Exception)
                {
                    
                }
                _ = SendCommandResultAsync(result);
            }
        }

        private static async Task SendCommandResultAsync(JObject result)
        {
            try
            {
                IHubContext context = GlobalHost.ConnectionManager.GetHubContext("CommandHub");
                await context.Clients.All.postResultCommand(result.ToString());
            }
            catch (Exception ex)
            {
                Trace.TraceError("Không thể gửi kết quả command {0}: {1}", result["commandName"], ex);
            }
        }

        private void DispatchCommand(string commandName, string message)
        {
            switch (commandName)
            {
                case CommandName.PRINT_VOUCHER:
                    ShowPrintingVoucherForm(commandName, message);
                    break;
                case CommandName.PRINT_REPORT:
                    PrintReport(commandName, message);
                    break;
                case CommandName.EXPORT_EXCEL_REPORT:
                    ExportExcelReport(commandName, message);
                    break;
                case CommandName.IMPORT_INVOICE_TAXDEPARTMENT:
                    ExecuteCommand(commandName, message, () =>
                    {
                        LoginTaxDepartment login = null;
                        ShowCommandForm(() => login = new LoginTaxDepartment(message, commandName));
                        if (login.OpenAutoScanList) ShowCommandForm(() => new FormTaxAutoScanList(login.ConfirmedVaoLink));
                    }, true);
                    break;
                case CommandName.IMPORT_INVOICE_TAXDECLARATION:
                    ExecuteCommand(commandName, message, () => ShowCommandForm(() => new LoginGetTaxDeclaration(message, commandName)), true);
                    break;
                case CommandName.SIGN_DATA:
                    SignData(message, commandName);
                    break;
                case CommandName.GET_DATA_MINVOICE:
                    ShowGetDataMInvoiceForm(commandName, message);
                    break;
                case CommandName.GET_DATA_BKAV:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataBkavService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.GET_DATA_VIETTEL:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataViettelService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.GET_DATA_VIETINVOICE:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataVietInvoiceService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.GET_DATA_KIOTVIET_PRODUCTS:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataKiotVietProductService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.GET_DATA_KIOTVIET_CUSTOMERS:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataKiotVietCustomerService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.GET_DATA_KIOTVIET_UNITS:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataKiotVietUnitService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.GET_DATA_KIOTVIET_INVOICES:
                    ExecuteCommand(commandName, message,
                        () => ShowCommandForm(() => new FormGetData(new GetDataKiotVietInvoiceService(message, commandName), message, commandName)), true);
                    break;
                case CommandName.CRM_SIGN_PDF:
                    ShowVacomCrmForm(message, commandName);
                    break;
                case CommandName.PUSH_INVOICE_AUTOSCAN:
                    PushAutoScanInvoices(commandName, message);
                    break;
                default:
                    throw new NotSupportedException("Command không được hỗ trợ: " + commandName);
            }
        }
        private void ShowCommandForm(Func<Form> formFactory)
        {
            if (IsDisposed || Disposing)
                throw new InvalidOperationException("Plugin đang đóng, không thể mở giao diện.");

            if (InvokeRequired)
                throw new InvalidOperationException("Phải mở giao diện trên UI thread.");

            using (Form commandForm = formFactory())
            {
                commandForm.StartPosition = FormStartPosition.CenterScreen;
                commandForm.ShowInTaskbar = true;
                commandForm.TopMost = true;
                commandForm.Shown += BringCommandFormToFront;
                commandForm.ShowDialog();
                commandForm.Shown -= BringCommandFormToFront;
            }
        }

        private static void BringCommandFormToFront(object sender, EventArgs e)
        {
            Form form = sender as Form;
            if (form == null)
                return;

            form.WindowState = FormWindowState.Normal;
            form.BringToFront();
            form.Activate();

            // TopMost chỉ dùng để đưa form lên trước lúc mới mở. Tắt ngay sau
            // khi Windows đã xử lý việc kích hoạt để form không che preview
            // hoặc các chương trình khác trong suốt quá trình chạy.
            try
            {
                form.BeginInvoke((Action)(() =>
                {
                    try
                    {
                        if (!form.IsDisposed && !form.Disposing)
                            form.TopMost = false;
                    }
                    catch (Exception ex)
                    {
                        Trace.TraceError("Không thể cập nhật cửa sổ command: {0}", ex);
                    }
                }));
            }
            catch (InvalidOperationException ex)
            {
                Trace.TraceError("Cửa sổ command đã đóng: {0}", ex);
            }
        }

        // Dùng lại form tiến trình của luồng import thủ công. ShowCommandForm chạy modal nên
        // chỉ trả kết quả về web sau khi người dùng đóng form.
        private void PushAutoScanInvoices(string commandName, string message)
        {
            ExecuteCommand(commandName, message, () =>
            {
                ShowCommandForm(() => new FormProgressImportInvoice(
                    JObject.Parse(message), commandName, new TaxAutoScanPushService()));
                _ = SendCommandResultAsync(new JObject
                {
                    ["commandName"] = commandName,
                    ["ok"] = true
                });
            }, true);
        }

        private void ShowPrintingVoucherForm(string commandName, string message)
        {
            ExecuteCommand(commandName, message,
                () => ShowCommandForm(() => new PrintingVoucherForm(commandName, message)), true);
        }

        private void ShowGetDataMInvoiceForm(string commandName, string message)
        {
            ExecuteCommand(commandName, message,
                () => ShowCommandForm(() => new FormGetData(new GetDataMinvoiceService(message, commandName), message, commandName)), true);
        }

        private void ShowVacomCrmForm(string message, string commandName)
        {
            ExecuteCommand(commandName, message, () =>
            {
                using (var form = new VacomCrmFrom(message, commandName))
                {
                    form.StartPosition = FormStartPosition.CenterScreen;
                    form.ShowInTaskbar = true;
                    form.TopMost = true;
                    form.Shown += BringCommandFormToFront;
                    form.ShowDialog();
                    var result = new JObject
                    {
                        ["commandName"] = commandName,
                        ["ok"] = string.IsNullOrEmpty(form.ErrorMsg)
                    };
                    if (!string.IsNullOrEmpty(form.ErrorMsg))
                    {
                        result["error"] = form.ErrorMsg;
                        result["errMessage"] = form.ErrorMsg;
                    }
                    _ = SendCommandResultAsync(result);
                }
            }, true);
        }
        private void PrintVoucher(string message)
        {
            JObject obj = JObject.Parse(message);
            JObject data = (JObject)obj["data"];

            JObject agent = (JObject)obj["agent"];
            string host = agent["host"].ToString();
            string token = agent["token"].ToString();
            string lang = agent["lang"].ToString();
            string dvcs = agent["dvcs"].ToString();
            string nam = agent["nam"].ToString();
            string user_agent = agent["user_agent"].ToString();

            PrintService printService = new PrintService(host, token, lang, dvcs, nam, user_agent, 1);
            printService.PrintVoucher(data.ToString());

            JObject result = new JObject();
            result.Add("commandName", CommandName.PRINT_VOUCHER);
            result.Add("data", data);
            result.Add("ok", true);
            _ = SendCommandResultAsync(result);
        }

        private void ExportExcelReport(string commandName, string message)
        {
            JObject result = new JObject();
            bool statusReturn = true;
            string FilePathExcel = "";
            Action selectPath = () =>
            {
                using (var form = new SelectPathFileForm("Excel"))
                {
                    if (form.ShowDialog() == DialogResult.OK)
                        FilePathExcel = form.FilePath;
                }
            };
            if (!IsHandleCreated || IsDisposed || Disposing)
                throw new InvalidOperationException("Giao diện plugin chưa sẵn sàng.");
            if (InvokeRequired)
                Invoke(selectPath);
            else
                selectPath();
            if (FilePathExcel == "")
            {
                result.Add("commandName", commandName);
                result.Add("ok", true);
                _ = SendCommandResultAsync(result);
                return;
            }
            JObject obj = JObject.Parse(message);
            JObject agent = (JObject)obj["agent"];
            string host = agent["host"].ToString();
            string token = agent["token"].ToString();
            string lang = agent["lang"].ToString();
            string dvcs = agent["dvcs"].ToString();
            string nam = agent["nam"].ToString();
            string user_agent = agent["user_agent"].ToString();
            JObject data = (JObject)obj["data"];
            var _printingService = new PrintService(host, token, lang, dvcs, nam, user_agent, 1);
            JObject infoReport = _printingService.GetInfoReport(Guid.Parse(data["report_id"].ToString()));
            DataSet dataSet = _printingService.GetDataReport(data);
            if (infoReport["TU_DONG"].ToString() == "C")
            {
                _printingService.ExportExcelReportAutoColumn(data, FilePathExcel);
            }
            else
            {
                string fileName = infoReport["REPORT_FILE"].ToString() + data["vnd_nt"].ToString();
                string voucherFolder = VacomConstant.REPORT_FOLDER + @"\" + lang;
                string filePath = Path.Combine(voucherFolder, fileName) + ".repx";
                Helps.CreateFolder(voucherFolder);
                if (!Helps.isFileExist(filePath))
                {
                    _printingService.DownloadFileReport(filePath, fileName);
                }
                FileInfo file = new FileInfo(filePath);
                if (file.Length.ToString() == "0")
                {
                    file.Delete();
                    statusReturn = false;
                    result.Add("errMessage", "Không có mẫu in hoặc mẫu in bị lỗi");
                }
                else
                {
                    _printingService.ExportExcelReport(filePath, dataSet, FilePathExcel);
                }

            }
            result.Add("commandName", commandName);
            result.Add("data", data);
            result.Add("ok", statusReturn);
            _ = SendCommandResultAsync(result);
            if (statusReturn)
            {
                Action showSuccess = () =>
                {
                    using (var dialogOwner = new Form())
                    {
                        dialogOwner.TopMost = true;
                        dialogOwner.ShowInTaskbar = false;
                        dialogOwner.StartPosition = FormStartPosition.CenterScreen;
                        dialogOwner.FormBorderStyle = FormBorderStyle.None;
                        dialogOwner.Size = new Size(1, 1);
                        dialogOwner.Opacity = 0;
                        dialogOwner.Show();
                        dialogOwner.Activate();
                        MessageBox.Show(
                            dialogOwner,
                            "Đã kết xuất thành công.",
                            "Thông báo",
                            MessageBoxButtons.OK,
                            MessageBoxIcon.Information);
                    }
                };
                if (InvokeRequired)
                    Invoke(showSuccess);
                else
                    showSuccess();
            }
        }
        private void ImportTaxData(string commandName, string message)
        {

        }
        private void SignData(string message, string commandName)
        {
            JObject obj = JObject.Parse(message);
            JObject data = (JObject)obj["data"];
            string stringData = data["signData"].ToString();
            JObject res = new JObject
            {
                ["commandName"] = commandName,
                ["ok"] = false
            };
            try
            {
                X509Certificate2 myCert = new X509Certificate2();
                var store = new X509Store(StoreLocation.CurrentUser);
                store.Open(OpenFlags.ReadOnly);
                var certificates = store.Certificates;
                foreach (var certificate in certificates)
                {
                    if (certificate.Subject.Contains("OID"))
                    {
                        myCert = certificate;
                        break;
                    }
                }


                if (myCert != null)
                {
                    var encoding = new System.Text.ASCIIEncoding();
                    byte[] byteSign = Encoding.ASCII.GetBytes(stringData);
                    RSACryptoServiceProvider rsas = new RSACryptoServiceProvider();
                    try
                    {
                        rsas = (RSACryptoServiceProvider)myCert.PrivateKey;
                    }
                    catch (Exception ex)
                    {
                        res.Add("message", "Không tìm thấy USB Token");
                        res["errMessage"] = "Không tìm thấy USB Token";
                        _ = SendCommandResultAsync(res);
                        return;
                    }
                    RSAParameters RSAParams = rsas.ExportParameters(false);
                    rsas.KeySize = 2048;
                    var signRSByte = rsas.SignData(byteSign, new System.Security.Cryptography.SHA256CryptoServiceProvider());
                    string result = Convert.ToBase64String(signRSByte);
                    bool isVerify = VerifySignedHash(byteSign, signRSByte, RSAParams);
                    if (isVerify)
                    {
                        res["ok"] = true;
                        res.Add("signData", result);
                    }
                    else
                    {
                        res["errMessage"] = "Không thể xác minh chữ ký.";
                    }
                }
                else
                {
                    res.Add("message", "Không tìm thấy USB Token");
                    res["errMessage"] = "Không tìm thấy USB Token";
                }
            }
            catch (Exception ex)
            {
                throw new InvalidOperationException("Không thể ký dữ liệu: " + ex.Message, ex);
            }
            _ = SendCommandResultAsync(res);
        }
        private void PrintReport(string commandName, string message)
        {
            bool statusReturn = true;
            JObject obj = JObject.Parse(message);
            JObject agent = (JObject)obj["agent"];
            JObject result = new JObject();
            string host = agent["host"].ToString();
            string token = agent["token"].ToString();
            string lang = agent["lang"].ToString();
            string dvcs = agent["dvcs"].ToString();
            string nam = agent["nam"].ToString();
            string user_agent = agent["user_agent"].ToString();
            JObject data = (JObject)obj["data"];
            var _printingService = new PrintService(host, token, lang, dvcs, nam, user_agent, 1);
            JObject infoReport = _printingService.GetInfoReport(Guid.Parse(data["report_id"].ToString()));
            DataSet dataSet = _printingService.GetDataReport(data);
            if (infoReport["TU_DONG"].ToString() == "C")
            {
                _printingService.ShowReportAutoColumn(data);
            }
            else
            {
                string fileName = infoReport["REPORT_FILE"].ToString() + data["vnd_nt"].ToString();
                string voucherFolder = VacomConstant.REPORT_FOLDER + @"\" + lang;
                string filePath = Path.Combine(voucherFolder, fileName) + ".repx";
                Helps.CreateFolder(voucherFolder);
                if (!Helps.isFileExist(filePath))
                {
                    _printingService.DownloadFileReport(filePath, fileName);
                }
                FileInfo file = new FileInfo(filePath);
                if (file.Length.ToString() == "0")
                {
                    file.Delete();
                    statusReturn = false;
                    result.Add("errMessage", "Không có mẫu in hoặc mẫu in bị lỗi");
                }
                else
                {
                    statusReturn = true;
                    _printingService.ShowReport(filePath, dataSet);
                }
            }
            result.Add("commandName", commandName);
            result.Add("data", data);
            result.Add("ok", statusReturn);
            _ = SendCommandResultAsync(result);
        }
        private void mniExit_Click(object sender, EventArgs e)
        {
            Application.Exit();
        }

        private void ShowMessage(string message)
        {
            Form form = Application.OpenForms[0];
            if (form.InvokeRequired)
            {
                var op = form.BeginInvoke((Action)(() =>
                {
                    MessageBox.Show(message);
                }));

                op.AsyncWaitHandle.WaitOne();
            }
            else
            {

                MessageBox.Show(message);
            }
        }

        private void mniUpdate_Click(object sender, EventArgs e)
        {
            string baseDir = AppDomain.CurrentDomain.BaseDirectory;
            string updateExe = Path.Combine(baseDir, VacomConstant.FILE_UPDATE_NAME);

            if (!File.Exists(updateExe))
            {
                MessageBox.Show(
                    "Không tìm thấy chương trình cập nhật:\n" + updateExe,
                    "Lỗi cập nhật",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error
                );
                return;
            }

            Process.Start(new ProcessStartInfo
            {
                FileName = updateExe,
                WorkingDirectory = baseDir,
                UseShellExecute = true
            });
            Application.Exit();
        }

        private void deleMauIn_Click(object sender, EventArgs e)
        {
            string contentFolder = VacomConstant.CONTENT_FOLDER;
            try
            {
                Directory.Delete(contentFolder, true);
            }
            catch (DirectoryNotFoundException)
            {
                // Mẫu in đã được xoá; bấm lại vẫn được xem là thành công.
            }
            catch (Exception ex) when (ex is IOException || ex is UnauthorizedAccessException)
            {
                MessageBox.Show(
                    "Không thể xoá mẫu in. Vui lòng đóng các file mẫu in đang mở và kiểm tra quyền truy cập thư mục."
                        + Environment.NewLine + "Chi tiết: " + ex.Message,
                    "Lỗi xoá mẫu in",
                    MessageBoxButtons.OK,
                    MessageBoxIcon.Error);
                return;
            }
            MessageBox.Show(LabelConstant.SUCCESS_DELETE_FOLDER_TEMPLATE);
        }

        private void signPDF_Click(object sender, EventArgs e)
        {
            Form form = Application.OpenForms[0];
            var frmSelect = new SignPdfForm();
            if (form.InvokeRequired)
            {
                var op = form.BeginInvoke((Action)(() =>
                {
                    frmSelect.ShowDialog();
                }));

                op.AsyncWaitHandle.WaitOne();
            }
            else
            {
                frmSelect.ShowDialog();
            }
        }

        public static bool VerifySignedHash(byte[] DataToVerify, byte[] SignedData, RSAParameters Key)
        {
            try
            {
                // Create a new instance of RSACryptoServiceProvider using the
                // key from RSAParameters.
                RSACryptoServiceProvider RSAalg = new RSACryptoServiceProvider();

                RSAalg.ImportParameters(Key);

                // Verify the data using the signature.  Pass a new instance of SHA256
                // to specify the hashing algorithm.
                return RSAalg.VerifyData(DataToVerify, SHA256.Create(), SignedData);
            }
            catch (CryptographicException e)
            {
                Console.WriteLine(e.Message);

                return false;
            }
        }

        private static void EnsureLocalCertificateInstalled()
        {
            try
            {
                var certPath = Path.Combine(AppDomain.CurrentDomain.BaseDirectory, "Certificates", "vacom-local.pfx");
                if (!File.Exists(certPath))
                    return;

                var cert = new X509Certificate2(certPath, "123456", X509KeyStorageFlags.MachineKeySet);
                var store = new X509Store(StoreName.Root, StoreLocation.LocalMachine);
                store.Open(OpenFlags.ReadWrite);

                bool installed = false;
                foreach (var c in store.Certificates)
                {
                    if (c.Thumbprint == cert.Thumbprint)
                    {
                        installed = true;
                        break;
                    }
                }

                if (!installed)
                {
                    store.Add(cert);
                }

                store.Close();
            }
            catch (Exception ex)
            {
                MessageBox.Show("Không thể cài chứng chỉ: " + ex.Message);
            }
        }

    }
}
