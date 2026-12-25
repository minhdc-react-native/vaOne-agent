using System;
using System.Drawing;
using System.Linq;
using System.Threading.Tasks;
using System.Windows.Forms;
using Vacom.Client.Services;

namespace Vacom.Client.Forms.GetData
{
  /// <summary>Hỏi OTP khi nhà cung cấp (KiotViet) chưa tin cậy thiết bị của plugin.</summary>
  internal sealed class FormOtp : Form
  {
    private readonly IOtpLogin _login;
    private readonly ComboBox _channel;
    private readonly Button _send;
    private readonly TextBox _otp;
    private readonly Button _verify;
    private readonly Label _status;
    private bool _sent;

    public FormOtp(IOtpLogin login, string providerName)
    {
      _login = login;
      Text = "Xác thực OTP " + providerName;
      ClientSize = new Size(440, 230);
      AutoScaleMode = AutoScaleMode.Font;
      StartPosition = FormStartPosition.CenterParent;
      FormBorderStyle = FormBorderStyle.FixedDialog;
      MaximizeBox = false;
      MinimizeBox = false;
      ShowInTaskbar = false;

      var label = new Label
      {
        Text = providerName + " yêu cầu xác thực OTP cho thiết bị này (chỉ cần một lần). Chọn nơi nhận mã rồi bấm Gửi mã:",
        Location = new Point(16, 12), Size = new Size(408, 36)
      };
      _channel = new ComboBox { Location = new Point(16, 54), Width = 290, DropDownStyle = ComboBoxStyle.DropDownList };
      foreach (string c in login.OtpChannels)
        _channel.Items.Add(new ChannelItem(c));
      if (_channel.Items.Count == 0)
        _channel.Items.Add(new ChannelItem(null));
      _channel.SelectedIndex = 0;
      _channel.Enabled = _channel.Items.Count > 1;

      _send = new Button { Text = "Gửi mã", Location = new Point(316, 52), Size = new Size(108, 28) };
      _otp = new TextBox { Location = new Point(16, 96), Width = 408, MaxLength = 6, Enabled = false };
      _status = new Label { Location = new Point(16, 126), Size = new Size(408, 48), ForeColor = Color.DimGray };
      _verify = new Button
      {
        Text = "Xác nhận", Location = new Point(196, 184), Size = new Size(108, 32), Enabled = false
      };
      var cancel = new Button
      {
        Text = "Hủy", Location = new Point(316, 184), Size = new Size(108, 32), DialogResult = DialogResult.Cancel
      };
      Controls.AddRange(new Control[] { label, _channel, _send, _otp, _status, _verify, cancel });
      AcceptButton = _verify;
      CancelButton = cancel;

      _send.Click += async (s, e) => await RunAsync(SendAsync);
      _verify.Click += async (s, e) => await RunAsync(VerifyAsync);
      _otp.KeyPress += (s, e) => e.Handled = !char.IsControl(e.KeyChar) && !char.IsDigit(e.KeyChar);
      _otp.TextChanged += (s, e) =>
      {
        // Dán vào vẫn lọt chữ: lọc lại chỉ giữ số.
        string digits = new string(_otp.Text.Where(char.IsDigit).ToArray());
        if (digits != _otp.Text)
        {
          _otp.Text = digits;
          _otp.SelectionStart = digits.Length;
          return;
        }
        _verify.Enabled = _sent && digits.Length == 6;
      };
      Shown += async (s, e) =>
      {
        if (!_channel.Enabled) await RunAsync(SendAsync);
      };
    }

    private async Task SendAsync()
    {
      string message = await _login.SendOtpAsync(((ChannelItem)_channel.SelectedItem).Channel, _sent);
      _sent = true;
      _send.Text = "Gửi lại";
      _otp.Enabled = true;
      _otp.Clear();
      _otp.Focus();
      ShowStatus(string.IsNullOrWhiteSpace(message) ? "Đã gửi mã OTP." : message, false);
    }

    private async Task VerifyAsync()
    {
      await _login.VerifyOtpAsync(_otp.Text.Trim());
      DialogResult = DialogResult.OK;
    }

    /// <summary>Khoá nút trong lúc gọi mạng, lỗi hiện ngay trên form để người dùng thử lại.</summary>
    private async Task RunAsync(Func<Task> action)
    {
      _send.Enabled = _verify.Enabled = false;
      try
      {
        await action();
      }
      catch (Exception ex)
      {
        if (!IsDisposed) ShowStatus(ex.Message, true);
      }
      finally
      {
        if (!IsDisposed)
        {
          _send.Enabled = true;
          _verify.Enabled = _sent && _otp.Text.Trim().Length == 6;
        }
      }
    }

    private void ShowStatus(string text, bool error)
    {
      _status.ForeColor = error ? Color.Firebrick : Color.DimGray;
      _status.Text = text;
    }

    private sealed class ChannelItem
    {
      public string Channel { get; }

      public ChannelItem(string channel)
      {
        Channel = channel;
      }

      public override string ToString()
      {
        switch ((Channel ?? "").ToLowerInvariant())
        {
          case "phone": return "Số điện thoại";
          case "email": return "Email";
          case "": return "Mặc định của tài khoản";
          default: return Channel;
        }
      }
    }
  }
}
