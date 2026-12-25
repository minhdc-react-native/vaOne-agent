namespace Vacom.Client.Forms.GetData
{
  partial class FormGetData
  {
    private System.ComponentModel.IContainer components = null;

    protected override void Dispose(bool disposing)
    {
      if (disposing && (components != null))
      {
        components.Dispose();
      }
      base.Dispose(disposing);
    }

    #region Windows Form Designer generated code

    private void InitializeComponent()
    {
      this.components = new System.ComponentModel.Container();
      System.ComponentModel.ComponentResourceManager resources = new System.ComponentModel.ComponentResourceManager(typeof(FormGetData));
      this.label1 = new System.Windows.Forms.Label();
      this.lblTotal = new System.Windows.Forms.Label();
      this.progressBar1 = new System.Windows.Forms.ProgressBar();
      this.btnCancel = new System.Windows.Forms.Button();
      this.bgwImport = new System.ComponentModel.BackgroundWorker();
      this.lblStatus = new System.Windows.Forms.Label();
      this.txtError = new System.Windows.Forms.TextBox();
      this.label2 = new System.Windows.Forms.Label();
      this.lblDate = new System.Windows.Forms.Label();
      this.bindingSource1 = new System.Windows.Forms.BindingSource(this.components);
      ((System.ComponentModel.ISupportInitialize)(this.bindingSource1)).BeginInit();
      this.SuspendLayout();
      // 
      // label1
      // 
      this.label1.AutoSize = true;
      this.label1.Font = new System.Drawing.Font("Microsoft Sans Serif", 7.8F, System.Drawing.FontStyle.Bold, System.Drawing.GraphicsUnit.Point, ((byte)(163)));
      this.label1.Location = new System.Drawing.Point(613, 30);
      this.label1.Margin = new System.Windows.Forms.Padding(4, 0, 4, 0);
      this.label1.Name = "label1";
      this.label1.Size = new System.Drawing.Size(177, 24);
      this.label1.TabIndex = 0;
      this.label1.Text = "Tổng số:";
      // 
      // lblTotal
      // 
      this.lblTotal.AutoSize = true;
      this.lblTotal.Font = new System.Drawing.Font("Microsoft Sans Serif", 7.8F, System.Drawing.FontStyle.Bold, System.Drawing.GraphicsUnit.Point, ((byte)(163)));
      this.lblTotal.ForeColor = System.Drawing.Color.Blue;
      this.lblTotal.Location = new System.Drawing.Point(798, 30);
      this.lblTotal.Margin = new System.Windows.Forms.Padding(4, 0, 4, 0);
      this.lblTotal.Name = "lblTotal";
      this.lblTotal.Size = new System.Drawing.Size(0, 24);
      this.lblTotal.TabIndex = 1;
      // 
      // progressBar1
      // 
      this.progressBar1.Location = new System.Drawing.Point(34, 77);
      this.progressBar1.Margin = new System.Windows.Forms.Padding(4, 5, 4, 5);
      this.progressBar1.Name = "progressBar1";
      this.progressBar1.Size = new System.Drawing.Size(823, 35);
      this.progressBar1.TabIndex = 2;
      // 
      // btnCancel
      // 
      this.btnCancel.Location = new System.Drawing.Point(364, 606);
      this.btnCancel.Margin = new System.Windows.Forms.Padding(4, 5, 4, 5);
      this.btnCancel.Name = "btnCancel";
      this.btnCancel.Size = new System.Drawing.Size(158, 48);
      this.btnCancel.TabIndex = 3;
      this.btnCancel.Text = "Hủy bỏ";
      this.btnCancel.UseVisualStyleBackColor = true;
      this.btnCancel.Click += new System.EventHandler(this.btnCancel_Click);
      // 
      // bgwImport
      // 
      this.bgwImport.WorkerReportsProgress = true;
      this.bgwImport.WorkerSupportsCancellation = true;
      this.bgwImport.DoWork += new System.ComponentModel.DoWorkEventHandler(this.bgwImport_DoWork);
      this.bgwImport.ProgressChanged += new System.ComponentModel.ProgressChangedEventHandler(this.bgwImport_ProgressChanged);
      this.bgwImport.RunWorkerCompleted += new System.ComponentModel.RunWorkerCompletedEventHandler(this.bgwImport_RunWorkerCompleted);
      // 
      // lblStatus
      // 
      this.lblStatus.AutoSize = true;
      this.lblStatus.Font = new System.Drawing.Font("Microsoft Sans Serif", 7.8F, System.Drawing.FontStyle.Bold, System.Drawing.GraphicsUnit.Point, ((byte)(163)));
      this.lblStatus.Location = new System.Drawing.Point(31, 115);
      this.lblStatus.Margin = new System.Windows.Forms.Padding(4, 0, 4, 0);
      this.lblStatus.Name = "lblStatus";
      this.lblStatus.Size = new System.Drawing.Size(0, 24);
      this.lblStatus.TabIndex = 4;
      // 
      // txtError
      // 
      this.txtError.Location = new System.Drawing.Point(34, 154);
      this.txtError.Margin = new System.Windows.Forms.Padding(4, 5, 4, 5);
      this.txtError.Multiline = true;
      this.txtError.Name = "txtError";
      this.txtError.ReadOnly = true;
      this.txtError.ScrollBars = System.Windows.Forms.ScrollBars.Vertical;
      this.txtError.Size = new System.Drawing.Size(820, 424);
      this.txtError.TabIndex = 5;
      // 
      // label2
      // 
      this.label2.AutoSize = true;
      this.label2.Font = new System.Drawing.Font("Microsoft Sans Serif", 7.8F, System.Drawing.FontStyle.Bold, System.Drawing.GraphicsUnit.Point, ((byte)(163)));
      this.label2.Location = new System.Drawing.Point(31, 30);
      this.label2.Margin = new System.Windows.Forms.Padding(4, 0, 4, 0);
      this.label2.Name = "label2";
      this.label2.Size = new System.Drawing.Size(64, 24);
      this.label2.TabIndex = 6;
      this.label2.Text = "Ngày:";
      // 
      // lblDate
      // 
      this.lblDate.AutoSize = true;
      this.lblDate.Font = new System.Drawing.Font("Microsoft Sans Serif", 7.8F, System.Drawing.FontStyle.Bold, System.Drawing.GraphicsUnit.Point, ((byte)(163)));
      this.lblDate.Location = new System.Drawing.Point(105, 30);
      this.lblDate.Margin = new System.Windows.Forms.Padding(4, 0, 4, 0);
      this.lblDate.Name = "lblDate";
      this.lblDate.Size = new System.Drawing.Size(0, 24);
      this.lblDate.TabIndex = 7;
      // 
      // FormGetData
      // 
      this.AutoScaleDimensions = new System.Drawing.SizeF(11F, 24F);
      this.AutoScaleMode = System.Windows.Forms.AutoScaleMode.Font;
      this.ClientSize = new System.Drawing.Size(891, 672);
      this.ControlBox = false;
      this.Controls.Add(this.lblDate);
      this.Controls.Add(this.label2);
      this.Controls.Add(this.txtError);
      this.Controls.Add(this.lblStatus);
      this.Controls.Add(this.btnCancel);
      this.Controls.Add(this.progressBar1);
      this.Controls.Add(this.lblTotal);
      this.Controls.Add(this.label1);
      this.Icon = ((System.Drawing.Icon)(resources.GetObject("$this.Icon")));
      this.Margin = new System.Windows.Forms.Padding(4, 5, 4, 5);
      this.Name = "FormGetData";
      this.StartPosition = System.Windows.Forms.FormStartPosition.CenterScreen;
      this.Text = "Tải dữ liệu";
      ((System.ComponentModel.ISupportInitialize)(this.bindingSource1)).EndInit();
      this.ResumeLayout(false);
      this.PerformLayout();
    }

    #endregion

    private System.Windows.Forms.Label label1;
    private System.Windows.Forms.Label lblTotal;
    private System.Windows.Forms.ProgressBar progressBar1;
    private System.Windows.Forms.Button btnCancel;
    private System.ComponentModel.BackgroundWorker bgwImport;
    private System.Windows.Forms.Label lblStatus;
    private System.Windows.Forms.TextBox txtError;
    private System.Windows.Forms.Label label2;
    private System.Windows.Forms.Label lblDate;
    private System.Windows.Forms.BindingSource bindingSource1;
  }
}
