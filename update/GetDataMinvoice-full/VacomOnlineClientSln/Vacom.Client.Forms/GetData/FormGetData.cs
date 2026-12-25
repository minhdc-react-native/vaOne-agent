using Microsoft.AspNet.SignalR;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Net;
using System.Windows.Forms;
using Vacom.Client.Core.Constant;
using Vacom.Client.Services;

namespace Vacom.Client.Forms.GetData
{
  /// <summary>
  /// Unified form for downloading data from various providers (Bkav, Viettel, MInvoice, KiotViet, etc.)
  /// </summary>
  public partial class FormGetData : Form
  {
    private readonly IGetDataService _service;
    private readonly string _commandName;
    private readonly JObject _parameter;
    private bool _hasError;
    private bool _resultSent;
    public string FolderPath { get; set; }

    public FormGetData()
    {
      InitializeComponent();
    }

    public FormGetData(IGetDataService service, string message, string commandName)
    {
      InitializeComponent();
      _service = service;
      _commandName = commandName;
      _parameter = JObject.Parse(message);
      Init();
    }

    private void Init()
    {
      // Dynamic title using i18n
      this.Text = string.Format(LabelConstant.FORM_TITLE_GET_DATA, _service.ProviderName);

      // Dynamic label for total count
      label1.Text = string.Format(LabelConstant.STATUS_TOTAL_LABEL, _service.DataTypeName);

      this.progressBar1.Minimum = 0;
      this.progressBar1.Value = 0;

      // Service gọi từ luồng nền: hộp OTP phải mở trên luồng UI.
      if (_service is IOtpGetDataService otpService)
        otpService.OtpPrompt = login => (bool)Invoke(new Func<bool>(() =>
        {
          using (var form = new FormOtp(login, _service.ProviderName))
            return form.ShowDialog(this) == DialogResult.OK;
        }));
    }

    private void bgwImport_DoWork(object sender, DoWorkEventArgs e)
    {
      BackgroundWorker worker = sender as BackgroundWorker;
      JObject model = (JObject)_parameter["data"];
      DateTime fromDate = Convert.ToDateTime(model["fromDate"].ToString());
      DateTime toDate = Convert.ToDateTime(model["toDate"].ToString());

      ChangeDate(string.Format("{0:dd/MM/yyyy} - {1:dd/MM/yyyy}", fromDate, toDate));
      ChangeStatus(string.Format(LabelConstant.STATUS_CONNECTING, _service.ProviderName));
      ChangeTotal("");

      // Step 1: Initialize (login/auth if needed)
      try
      {
        var initTask = _service.InitializeAsync();
        initTask.Wait();
        if (!initTask.Result)
        {
          SetError(string.Format(LabelConstant.ERROR_LOGIN_FAILED, _service.ProviderName));
          return;
        }
      }
      catch (AggregateException aex)
      {
        string msg = aex.InnerException?.Message ?? aex.Message;
        SetError(string.Format(LabelConstant.ERROR_LOAD_DATA, msg));
        return;
      }
      catch (Exception ex)
      {
        SetError(string.Format(LabelConstant.ERROR_LOAD_DATA, ex.Message));
        return;
      }

      ChangeStatus(string.Format(LabelConstant.STATUS_LOGIN_SUCCESS, _service.DataTypeName));

      int page = 0;
      int totalProcessed = 0;

      // Step 2: Fetch data page by page
      while (true)
      {
        if (worker.CancellationPending)
        {
          e.Cancel = true;
          break;
        }

        DataPageResult pageResult = null;
        try
        {
          ChangeStatus(string.Format(LabelConstant.STATUS_LOADING_PAGE, page + 1));
          var task = _service.GetPageAsync(fromDate, toDate, page);
          task.Wait();
          pageResult = task.Result;
        }
        catch (AggregateException aex)
        {
          string msg = aex.InnerException?.Message ?? aex.Message;
          SetError(string.Format(LabelConstant.ERROR_LOAD_DATA, msg));
          break;
        }
        catch (Exception ex)
        {
          SetError(string.Format(LabelConstant.ERROR_LOAD_DATA, ex.Message));
          break;
        }

        // No more data
        if (pageResult?.Items == null || pageResult.Items.Count == 0)
        {
          ChangeStatus(string.Format(LabelConstant.STATUS_PAGE_EMPTY, _service.DataTypeName, page + 1));
          break;
        }

        ChangeStatus(string.Format(LabelConstant.STATUS_PROCESSING_PAGE, page + 1, pageResult.Items.Count, _service.DataTypeName));

        if (pageResult.TotalCount > 0)
        {
          ChangeTotalProgressBar(pageResult.TotalCount);
        }

        ChangeTotal((totalProcessed + pageResult.Items.Count).ToString());
        JArray postData = new JArray();

        // Step 3: Process each item
        for (int i = 0; i < pageResult.Items.Count; i++)
        {
          if (worker.CancellationPending)
          {
            e.Cancel = true;
            break;
          }

          var item = (JObject)pageResult.Items[i];

          // Check if item should be included
          if (!_service.ShouldInclude(item))
          {
            continue;
          }

          JObject itemMap = null;
          try
          {
            ChangeStatus(string.Format(LabelConstant.STATUS_PROCESSING_ITEM,
                _service.DataTypeName, _service.GetItemDisplayName(item)));
            itemMap = _service.MapToVacom(item);
          }
          catch (Exception ex)
          {
            SetError("Lỗi map dữ liệu: " + ex.Message);
            continue;
          }

          // Skip if MapToVacom returned null (e.g., tax status check failed)
          if (itemMap == null)
          {
            continue;
          }

          postData.Add(itemMap);
          totalProcessed++;
        }

        // Step 4: Import data in batches
        if (postData.Count > 0)
        {
          PostData(postData);
          worker.ReportProgress(totalProcessed);
          System.Threading.Thread.Sleep(500);
        }

        if (!pageResult.HasMore)
        {
          break;
        }

        page++;
      }
    }

    private void bgwImport_ProgressChanged(object sender, ProgressChangedEventArgs e)
    {
      IncrementProgressBar(e.ProgressPercentage);
    }

    private void bgwImport_RunWorkerCompleted(object sender, RunWorkerCompletedEventArgs e)
    {
      ChangeStatus(LabelConstant.STATUS_COMPLETED);
      btnCancel.Text = "Đóng";

      // Trả kết quả ngay khi chạy xong, không đợi người dùng bấm "Đóng" - nếu không
      // trang web treo ở màn hình chờ.
      string error = e.Error != null ? e.Error.Message : (_hasError ? txtError.Text.Trim() : null);
      PostResult(e.Error == null && !e.Cancelled && !_hasError, error, e.Cancelled);
    }

    private void btnCancel_Click(object sender, EventArgs e)
    {
      if (btnCancel.Text == "Đóng")
      {
        this.Close();
        return;
      }

      if (bgwImport.WorkerSupportsCancellation)
      {
        bgwImport.CancelAsync();
      }
    }

    protected override void OnShown(EventArgs e)
    {
      base.OnShown(e);
      this.Activate();
      bgwImport.RunWorkerAsync();
    }

    /// <summary>Đóng bằng nút X / Esc khi worker chưa xong cũng phải giải phóng trang web.</summary>
    protected override void OnFormClosed(FormClosedEventArgs e)
    {
      base.OnFormClosed(e);
      PostResult(false, "Người dùng đã đóng cửa sổ lấy dữ liệu.", true);
    }

    /// <summary>Bắn kết quả về trang web đúng một lần.</summary>
    private void PostResult(bool ok, string errorMessage, bool cancelled)
    {
      if (_resultSent) return;
      _resultSent = true;

      JObject result = new JObject
      {
        ["commandName"] = _commandName,
        ["ok"] = ok
      };
      if (!string.IsNullOrWhiteSpace(errorMessage))
        result["errMessage"] = errorMessage;
      if (cancelled)
        result["cancelled"] = true;
      // Key thiết bị vừa qua OTP: web lưu vào BhtDele KIOTVIET_FINGERPRINT, kể cả khi bước sau lỗi.
      string fingerPrintKey = (_service as IOtpGetDataService)?.NewFingerPrintKey;
      if (!string.IsNullOrEmpty(fingerPrintKey))
        result["fingerPrintKey"] = fingerPrintKey;

      try
      {
        IHubContext context = GlobalHost.ConnectionManager.GetHubContext("CommandHub");
        context.Clients.All.postResultCommand(result.ToString());
      }
      catch
      {
        // Mất kết nối SignalR: không chặn việc đóng form.
      }
    }

    private bool PostData(JArray array)
    {
      if (array.Count == 0) return true;
      ChangeStatus(string.Format(LabelConstant.STATUS_SAVING, _service.DataTypeName));

      int batchSize = 100;
      List<JArray> batches = SplitArrayIntoBatches(array, batchSize);

      for (int i = 0; i < batches.Count; i++)
      {
        try
        {
          JObject obj = new JObject();
          obj.Add("data", batches[i]);
          _service.Import(obj);
          return true;
        }
        catch (WebException ex)
        {
          string error = ex.Message;
          HttpWebResponse response = ex.Response as HttpWebResponse;
          if (response != null)
          {
            StreamReader streamReader = new StreamReader(response.GetResponseStream(), true);
            error = streamReader.ReadToEnd();
          }
          SetError(string.Format(LabelConstant.ERROR_SAVE, _service.DataTypeName, error));
        }
        catch (Exception ex)
        {
          SetError(string.Format(LabelConstant.ERROR_SAVE, _service.DataTypeName, ex.Message));
        }
      }
      return true;
    }

    #region UI Helper Methods

    private void ChangeStatus(string text)
    {
      if (this.InvokeRequired)
      {
        this.BeginInvoke(new MethodInvoker(() => lblStatus.Text = text));
        return;
      }
      lblStatus.Text = text;
    }

    private void ChangeTotal(string text)
    {
      if (this.InvokeRequired)
      {
        this.BeginInvoke(new MethodInvoker(() => lblTotal.Text = text));
        return;
      }
      lblTotal.Text = text;
    }

    private void ChangeDate(string text)
    {
      if (this.InvokeRequired)
      {
        this.BeginInvoke(new MethodInvoker(() => lblDate.Text = text));
        return;
      }
      lblDate.Text = text;
    }

    private void IncrementProgressBar(int count)
    {
      if (this.InvokeRequired)
      {
        this.BeginInvoke(new MethodInvoker(() =>
            progressBar1.Value = count > progressBar1.Maximum ? progressBar1.Maximum : count));
        return;
      }
      progressBar1.Value = count > progressBar1.Maximum ? progressBar1.Maximum : count;
    }

    private void ChangeTotalProgressBar(int count)
    {
      if (this.InvokeRequired)
      {
        this.BeginInvoke(new MethodInvoker(() => progressBar1.Maximum = count));
        return;
      }
      progressBar1.Maximum = count;
    }

    private void SetError(string msg)
    {
      _hasError = true;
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

    #endregion
  }
}
