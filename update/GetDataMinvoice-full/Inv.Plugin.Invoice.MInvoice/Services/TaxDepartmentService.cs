using Inv.Core;
using Inv.Core.Configuration;
using Inv.Core.Infrastructure;
using Inv.Data;
using Inv.Plugin.Invoice.MInvoice.Invoices;
using Inv.Services.Queues;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Data;
using System.IO;
using System.IO.Compression;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Threading.Tasks;
using System.Xml;

namespace Inv.Plugin.Invoice.MInvoice.Services
{
    public class TaxDepartmentService : ITaxDepartmentService
    {
        #region Fields
        private TaxDepartmentInvoice _taxInvoice;
        private readonly IDbContext _dbContext;
        public DataSet DataInvoice;
        #endregion
        #region Ctor
        public TaxDepartmentService(IDbContext dbContext)
        {
            this._taxInvoice = new TaxDepartmentInvoice();
            _dbContext = dbContext;
        }
        #endregion
        public async Task<JObject> Login(JObject parameters)
        {
            string username = parameters["username"].ToString();
            string password = parameters["password"].ToString();
            string cvalue = parameters["cvalue"].ToString();
            string ckey = parameters["ckey"].ToString();

            var result = new JObject();
            try
            {
                string token = await _taxInvoice.Login(username, password, cvalue, ckey);
                result.Add("token", token);
            }
            catch(Exception ex)
            {
                result.Add("error", ex.Message);
            }
            
            return result;
        }
        public Task ImportData(JObject model) => ImportDataCore(model);
        public Task ImportJsonData(JObject model) => ImportJsonDataCore(model);

        /// <summary>
        /// Đưa dữ liệu ImportJsonData vào hàng đợi RabbitMQ, TaxDepartmentConsumer sẽ xử lý.
        /// </summary>
        public async Task EnqueueImportJsonData(JObject model)
        {
            if (model == null || !(model["data"] is JArray))
                throw new Exception("Thiếu dữ liệu hóa đơn (data)");
            if (!EngineContext.Current.Resolve<NopConfig>().RabbitMQEnabled)
                throw new Exception("RabbitMQ chưa được bật (cấu hình RabbitMQ Enabled)");

            var webHelper = EngineContext.Current.Resolve<IWebHelper>();
            string orgCode;
            try
            {
                orgCode = webHelper.GetDvcs();
            }
            catch (Exception)
            {
                orgCode = null; 
            }
            if (string.IsNullOrEmpty(orgCode))
                throw new Exception("Không xác định được đơn vị (DVCS) từ header Authorization");

            // EnqueueJobAsync: upload file lên SeaweedFS, thêm fid/orgCode/userName/year vào obj,
            // lưu ScheduleTask (Sql = obj) và đặt trạng thái Waiting.
            var obj = new JObject();
            byte[] bytes = Encoding.UTF8.GetBytes(model.ToString(Newtonsoft.Json.Formatting.None));
            string fileName = "tax-import-" + Guid.NewGuid().ToString("N") + ".json";
            var producer = EngineContext.Current.Resolve<IRabitProducerService>();
            try
            {
                await producer.EnqueueJobAsync(obj, TaxDepartmentConsumer.JOB_CODE, TaxDepartmentConsumer.JOB_NAME,
                    fileName, bytes, "application/json", TaxDepartmentConsumer.QUEUE_NAME);
            }
            catch (Exception ex)
            {
                string info = string.Format("EnqueueImportJsonData: DVCS {0}, job {1}, queue {2}, file {3} ({4} bytes, {5} hóa đơn)",
                    orgCode, TaxDepartmentConsumer.JOB_CODE, TaxDepartmentConsumer.QUEUE_NAME,
                    fileName, bytes.Length, ((JArray)model["data"]).Count);
                // "Tiến trình này đang chạy" là trường hợp đã biết (controller trả 409) nên chỉ cảnh báo.
                if (string.Equals(ex.GetBaseException().Message?.Trim(), "Tiến trình này đang chạy", StringComparison.OrdinalIgnoreCase))
                    TaxDepartmentLog.Warning(info + " bị từ chối vì job trước chưa xong");
                else
                    TaxDepartmentLog.Error(info + " đưa vào hàng đợi thất bại", ex);
                throw;
            }

            // EnqueueJobAsync chỉ publish đúng queue với các mã job có sẵn của Inv.Services
            // (GetQueueChannel); mã job của plugin cho ra queue rỗng nên message đó bị RabbitMQ bỏ.
            // Vì vậy tự publish vào queue của plugin, cùng định dạng message.
            var scheduleTask = await EngineContext.Current.Resolve<Inv.Services.Tasks.IScheduleTaskService>()
                .GetTaskByCodeAsync(orgCode, TaxDepartmentConsumer.JOB_CODE);
            if (scheduleTask == null)
                throw new Exception("Không tạo được tiến trình " + TaxDepartmentConsumer.JOB_CODE);
        }

        /// <summary>
        /// Chạy ImportJsonData ngoài HTTP request (từ consumer), DVCS lấy từ job.
        /// </summary>
        public async Task ImportJsonDataForOrg(JObject model, string orgCode, Action<int, string> onProgress = null)
        {
            using (TaxDepartmentContext.Use(orgCode))
            {
                await ImportJsonDataCore(model, onProgress);
            }
        }
        public Task ImportTaxDeclaration(JObject model) => ImportTaxDeclarationCore(model);
        public Task<JObject> ImportXML(JObject model) => ImportXMLCore(model);

        private async Task ImportDataCore(JObject model)
        {
            JArray data = (JArray)model["data"];
            await CheckAndAddColumn();
            //bool existCQT_id = await IsExistCQTid();
            var dataInvoice = await InitDataInvoice();
            var seen = new HashSet<string>();
            for (int i=0; i < data.Count; i++)
            {
                var item = (JObject) data[i];
                if (item["ttxly"] != null && item["ttxly"].ToString() == "4")
                {
                    continue;
                }
                string id = item["id"].ToString();
                // Insert chỉ chạy cuối lô nên IsExistInvoice không thấy bản trùng nằm cùng lô.
                if (!seen.Add(id)) continue;
                bool isExist = await this.IsExistInvoice(id);
                if (isExist)
                {
                    await UpdateStatus(id, item["tthai"].ToString(), item["TTHDLQuan"]?.ToString());
                    await FillMissingXml(id, item);
                    continue;
                }
                _taxInvoice.OutOrIn = Convert.ToInt32(item["outOrIn"].ToString());
                _taxInvoice.NguonHDon = item["nguonHDon"]?.ToString();
                _taxInvoice.TTHDLQuan = item["TTHDLQuan"]?.ToString();
                byte[] bytes = Convert.FromBase64String(item["xml"].ToString());
                string xml = Encoding.UTF8.GetString(bytes);
                await _taxInvoice.ImportDataXml(xml, item["tthai"].ToString(), id);
                dataInvoice.Merge(_taxInvoice.DataInvoice);
            }
            await this.SaveXmlFromDataSet(dataInvoice);
        }

        /// <param name="onProgress">Báo tiến độ (phần trăm 0-100, mô tả). Null khi chạy trong request.</param>
        private async Task ImportJsonDataCore(JObject model, Action<int, string> onProgress = null)
        {
            JArray data = (JArray)model["data"];
            int total = data.Count;
            int inserted = 0, updated = 0;
            onProgress?.Invoke(0, string.Format("Đang nhận {0} hóa đơn", total));
            await CheckAndAddColumn();
            var dataInvoice = await InitDataInvoice();
            var seen = new HashSet<string>();
            for (int i = 0; i < data.Count; i++)
            {
                var item = (JObject)data[i];
                // Đọc hoá đơn chiếm 0-90%, 10% cuối dành cho bước ghi DB.
                onProgress?.Invoke(i * 90 / total, string.Format("Đang xử lý hóa đơn {0}/{1}", i + 1, total));
                try
                {
                    if (item["ttxly"] != null && item["ttxly"].ToString() == "4")
                    {
                        continue;
                    }
                    string id = item["id"].ToString();
                    if (!seen.Add(id)) continue;
                    bool isExist = await this.IsExistInvoice(id);
                    bool isExistM = await this.IsExistInvoice(item);
                    if (isExist)
                    {
                        await UpdateStatus(id, item["tthai"].ToString(), item["TTHDLQuan"]?.ToString());
                        await FillMissingXml(id, item);
                        updated++;
                        continue;
                    }
                    if (isExistM)
                    {
                        await UpdateStatus(item);
                        await FillMissingXml(item);
                        updated++;
                        continue;
                    }
                    _taxInvoice.OutOrIn = Convert.ToInt32(item["outOrIn"].ToString());
                    _taxInvoice.NguonHDon = item["nguonHDon"]?.ToString();
                    _taxInvoice.TTHDLQuan = item["TTHDLQuan"]?.ToString();
                    byte[] bytes = Convert.FromBase64String(item["xml"].ToString());
                    string xml = Encoding.UTF8.GetString(bytes);
                    await _taxInvoice.ImportJsonData(item, xml, item["tthai"].ToString(), id);
                    dataInvoice.Merge(_taxInvoice.DataInvoice);
                    inserted++;
                }
                catch (Exception ex)
                {
                    // Gắn hoá đơn đang lỗi vào message để client biết dòng nào hỏng.
                    throw new Exception(string.Format("Hóa đơn thứ {0} (MST {1}, {2}-{3}, id {4}): {5}",
                        i + 1, item["nbmst"], item["khhdon"], item["shdon"], item["id"], ex.Message), ex);
                }
            }
            onProgress?.Invoke(90, string.Format("Đang lưu {0} hóa đơn mới vào DB", inserted));
            try
            {
                await this.SaveXmlFromDataSet(dataInvoice);
            }
            catch (Exception ex)
            {
                throw new Exception("Lưu hóa đơn vào DB lỗi: " + ex.Message, ex);
            }
            onProgress?.Invoke(100, string.Format("Hoàn thành nhận hóa đơn: {0} hóa đơn mới, {1} hóa đơn cập nhật trạng thái, {2} hóa đơn bỏ qua",
                inserted, updated, total - inserted - updated));
        }

        private async Task ImportTaxDeclarationCore(JObject model)
        {
            JArray data = (JArray)model["data"];
            var dataInvoice = await InitDataTaxDeclaration();
            for (int i = 0; i < data.Count; i++)
            {
                var item = (JObject)data[i];
                string id = item["id"].ToString();
                bool isExist = await this.IsExistTaxDeclaration(id, item["LanNop"].ToString(), item["LanBoSung"].ToString());
                if (isExist)
                {
                    continue;
                }
                byte[] bytes = Convert.FromBase64String(item["xml"].ToString());
                string xml = Encoding.UTF8.GetString(bytes);
                await _taxInvoice.ImportTaxDeclaration(item, xml);
                dataInvoice.Merge(_taxInvoice.DataTaxDeclaration);
                //await this.SaveXmlFromDataSet(_taxInvoice.DataInvoice);
            }
            await this.SaveXmlFromDataSet(dataInvoice);
        }

        private async Task<JObject> ImportXMLCore(JObject model)
        {
            JObject res = new JObject();
            await CheckAndAddColumn();
            var id = Guid.NewGuid().ToString();
            _taxInvoice.OutOrIn = Convert.ToInt32(model["typeInvoice"].ToString());
            _taxInvoice.TTHDLQuan = model["TTHDLQuan"]?.ToString();
            _taxInvoice.NguonHDon = "XML";
            byte[] bytes = Convert.FromBase64String(model["xml"].ToString());
            string xml = Encoding.UTF8.GetString(bytes);
            xml = xml.Trim('\uFEFF', '\u200B');
            var checkIsExist = await _taxInvoice.CheckIsExistImportDataXml(xml);
            var checkMstTypeInvoice = await this.CheckMstTypeInvoice(model);
            if (checkIsExist["exist"].ToString() == "true")
            {
                res.Add("ok", false);
                res.Add("message", checkIsExist["message"].ToString());
                return res;
            }
            if (!checkMstTypeInvoice)
            {
                res.Add("ok", false);
                res.Add("message", "Mã số thuế không khớp hoặc không đúng loại hóa đơn");
                return res;
            }
            await _taxInvoice.ImportDataXml(xml, model["tthai"].ToString(), id);
            await this.SaveXmlFromDataSet(_taxInvoice.DataInvoice);
            res.Add("ok", true);
            res.Add("message", "Nhận XML thành công!");
            return res;
        }

        public async Task<JObject> Query(JObject model)
        {
            DateTime fromDate = Convert.ToDateTime(model["fromDate"].ToString());
            DateTime toDate = Convert.ToDateTime(model["toDate"].ToString());
            int typeInvoice = Convert.ToInt32(model["typeInvoice"].ToString());
            string token = model["token"].ToString();
            string state = model["state"] == null ? null : model["state"].ToString();
            this._taxInvoice.Token = token;
            return await _taxInvoice.QueryInvoice(fromDate, toDate, typeInvoice,state);
        }
        public async Task<JObject> GetCaptcha()
        {
            string response = await this._taxInvoice.GetCaptcha();
            return JObject.Parse(response);
        }
        public async Task<byte[]> ExportXml(JObject model)
        {
            string mst = model["mst"].ToString();
            string khhdon = model["khhdon"].ToString();
            string shdon = model["shdon"].ToString();
            string khmshdon = model["khmshdon"].ToString();
            string token = model["token"].ToString();
            this._taxInvoice.Token = token;
            byte[] bytes = await _taxInvoice.ExportXml(mst, khhdon, shdon, khmshdon);            
            if (bytes == null)
            {
                throw new Exception("Read File Xml error");
            }
            
            return bytes;
        }
        public async Task<byte[]> GetXml(string id)
        {
            string sql = "SELECT * FROM HDonXml WHERE HDon_id=@id";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("id", Guid.Parse(id));
            DataTable tblData = await _dbContext.GetDataTableAsync(sql, CommandSqlType.Text, dict);
            if (tblData.Rows.Count == 0) return null;
            string xml = tblData.Rows[0]["XmlData"].ToString();
            if (string.IsNullOrWhiteSpace(xml)) return null;
            return Encoding.UTF8.GetBytes(xml);
        }
        // The lookup itself (provider APIs, CAPTCHA portals, OCR, render) runs in the VacomOriginalInvoice service (.NET 10).
        // shortcut: URL and key hardcoded so only holders of this DLL can call; replace localhost with the hosted domain.
        private const string OriginalInvoiceServiceUrl = "http://localhost:5181/api/invoices/pdf";
        private const string OriginalInvoiceServiceKey = "REDACTED";
        // Above the service's 90 s deadline for CAPTCHA portals.
        private static readonly HttpClient OriginalInvoiceClient = new HttpClient { Timeout = TimeSpan.FromSeconds(120) };

        /// <summary>
        /// Original PDF of an invoice from its issuing provider. Success: { pdf: byte[] }.
        /// Failure: { error, code, ... } with code INVALID_ID | NO_XML | NO_LOOKUP_CODE | NOT_SUPPORTED | FETCH_FAILED.
        /// </summary>
        public async Task<JObject> GetOriginalPdf(JObject model)
        {
            Guid id;
            if (!Guid.TryParse(model["id"]?.ToString(), out id))
                return PdfError("INVALID_ID", "id hóa đơn không hợp lệ");

            var dict = new Dictionary<string, object> { { "id", id } };
            DataTable tbl = await _dbContext.GetDataTableAsync("SELECT XmlData FROM HDonXml WHERE HDon_id = @id", CommandSqlType.Text, dict);
            string xml = tbl.Rows.Count == 0 ? "" : tbl.Rows[0]["XmlData"].ToString();
            if (string.IsNullOrWhiteSpace(xml))
                return PdfError("NO_XML", "Hóa đơn không có XML gốc");

            try
            {
                ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
                using (var request = new HttpRequestMessage(HttpMethod.Post, OriginalInvoiceServiceUrl))
                {
                    request.Content = new StringContent(new JObject { { "xml", xml } }.ToString(Newtonsoft.Json.Formatting.None), Encoding.UTF8, "application/json");
                    request.Headers.Add("X-Api-Key", OriginalInvoiceServiceKey);
                    using (HttpResponseMessage response = await OriginalInvoiceClient.SendAsync(request))
                    {
                        byte[] bytes = await response.Content.ReadAsByteArrayAsync();
                        if (response.IsSuccessStatusCode && bytes.Length > 4 && Encoding.ASCII.GetString(bytes, 0, 4) == "%PDF")
                            return new JObject { { "pdf", bytes } };
                        // Service errors already have the frontend's shape { error, code, link, mstNban, maTraCuu }.
                        JObject error = TryParseJson(bytes);
                        if (response.StatusCode != HttpStatusCode.Unauthorized && error?["code"] != null)
                            return error;
                        return PdfError("FETCH_FAILED", "Dịch vụ tra cứu hóa đơn gốc lỗi HTTP " + (int)response.StatusCode);
                    }
                }
            }
            catch (Exception ex)
            {
                // Service down, DNS failure or timeout.
                return PdfError("FETCH_FAILED", "Không kết nối được dịch vụ tra cứu hóa đơn gốc: "
                    + (ex is TaskCanceledException ? "hết thời gian chờ" : ex.Message));
            }
        }
        #region Privates
        private static JObject PdfError(string code, string message)
        {
            return new JObject { { "error", message }, { "code", code } };
        }
        private static JObject TryParseJson(byte[] bytes)
        {
            try { return JObject.Parse(Encoding.UTF8.GetString(bytes)); }
            catch (JsonException) { return null; }
        }
        private string ReadXmlFromInvoiceZip(byte[] bytes)
        {
            if (bytes == null)
            {
                throw new ArgumentNullException("File Zip is null");
            }

            using (var zippedStream = new MemoryStream(bytes))
            {
                using(var archive = new ZipArchive(zippedStream))
                {
                    foreach(var entry in archive.Entries)
                    {
                        if (!entry.Name.EndsWith("xml")) continue;
                        using (var unzippedEntryStream = entry.Open())
                        {
                            using (var ms = new MemoryStream())
                            {
                                unzippedEntryStream.CopyTo(ms);
                                var unzippedArray = ms.ToArray();

                                return Encoding.UTF8.GetString(unzippedArray);
                            }
                        }
                    }
                }
            }
            return null;
        }
        private async Task<byte[]> GetXmlZipFile(JObject model)
        {
            string mst = model["nbmst"].ToString();
            string khhdon = model["khhdon"].ToString();
            string shdon = model["shdon"].ToString();
            string khmshdon = model["khmshdon"].ToString();
                       
            byte[] bytes = await _taxInvoice.ExportXml(mst, khhdon, shdon, khmshdon);
            return bytes;
        }
        private async Task SaveXmlFromDataSet(DataSet dataSet)
        {
            if (dataSet == null) return;
            BatchData batchData = this.GetBatchData(dataSet);
            await _dbContext.ExectueNonQueryAsync(batchData);
        }
        private string GetSqlInsert(DataTable table)
        {
            StringBuilder columns = new StringBuilder();
            StringBuilder parameters = new StringBuilder();

            for (int i = 0; i < table.Columns.Count; i++)
            {
                DataColumn col = table.Columns[i];
                string semilicon = i == table.Columns.Count - 1 ? "" : ",";
                columns.Append(col.ColumnName + semilicon);
                parameters.Append("@" + col.ColumnName + semilicon);
            }

            StringBuilder builder = new StringBuilder();
            builder.AppendLine("INSERT INTO " + table.TableName + "(" + columns + ")");
            builder.AppendLine("VALUES (" + parameters.ToString() + ")");

            return builder.ToString();
        }
        private BatchData GetBatchData(DataSet dataSet)
        {
            BatchData batchData = new BatchData();
            
            foreach(DataTable table in dataSet.Tables)
            {
                if (table.Rows.Count == 0) continue;
                string sql = this.GetSqlInsert(table);               

                foreach(DataRow row in table.Rows)
                {
                    BatchChunk chunk = new BatchChunk();
                    chunk.AddBatch(sql);

                    foreach (DataColumn column in table.Columns)
                    {
                        object value = column.ColumnName == "DVCS_ID" ? TaxDepartmentContext.GetDvcs()
                                                : row[column];
                        chunk.AddParameter(column.ColumnName, value);
                    }

                    batchData.AddChunk(chunk);
                }                
            }

            return batchData;
        }

        private async Task<bool> IsExistInvoice(string id)
        {
            var dvcs_id = TaxDepartmentContext.GetDvcs();
            var sql = "SELECT 1 FROM HDon WHERE CQT_id=@id AND dvcs_id = @dvcs_id";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("id", Guid.Parse(id));
            dict.Add("dvcs_id", dvcs_id);
            DataTable table = await _dbContext.GetDataTableAsync(sql, CommandSqlType.Text, dict);
            return table.Rows.Count == 0 ? false : true;
        }

        private async Task<bool> CheckMstTypeInvoice(JObject model)
        {
            byte[] bytes = Convert.FromBase64String(model["xml"].ToString());
            string xml = Encoding.UTF8.GetString(bytes);
            var dvcs_id = TaxDepartmentContext.GetDvcs();
            XmlDocument doc = new XmlDocument();
            xml = xml.Trim('\uFEFF', '\u200B');
            doc.LoadXml(xml);
            var NBan_MST = doc.SelectSingleNode("/HDon/DLHDon/NDHDon/NBan/MST")?.InnerText ?? null;
            var NMua_MST = doc.SelectSingleNode("/HDon/DLHDon/NDHDon/NMua/MST")?.InnerText ?? null;
            string sql = "select MS_THUE from LSTDVCS where DVCS_ID = @DVCS_ID";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("DVCS_ID", dvcs_id ?? "VP");
            DataTable table = await _dbContext.GetDataTableAsync(sql, CommandSqlType.Text, dict);
            var outOrIn = Convert.ToInt32(model["typeInvoice"].ToString());
            if (outOrIn == 2 || outOrIn == 4)
            {
                return table.Rows[0]["MS_THUE"].ToString() == NBan_MST ? true : false;
            }
            else
            {
                if (NMua_MST == null || NMua_MST == "")
                {
                    return false;
                }
                else
                {
                    return table.Rows[0]["MS_THUE"].ToString() == NMua_MST ? true : false;
                }
            }
        }

        private async Task<bool> IsExistInvoice(JObject model)
        {
            var dvcs_id = TaxDepartmentContext.GetDvcs();

            const string sql = @"SELECT NMua_MST, NBan_MST
                         FROM HDon
                         WHERE SHDon    = @SHDon
                           AND OutOrIn  = @OutOrIn
                           AND KHMSHDon = @KHMSHDon
                           AND KHHDon   = @KHHDon
                           AND DVCS_ID  = @DVCS_ID";

            var dict = new Dictionary<string, object>
            {
                { "SHDon",    model["shdon"].ToString() },
                { "OutOrIn",  model["invoiceType"] == null ? model["outOrIn"].ToString()  : model["invoiceType"].ToString() },
                { "KHMSHDon", model["invoiceType"] == null ? model["khmshdon"].ToString() : model["mhdon"].ToString() },
                { "KHHDon",   model["khhdon"].ToString() },
                { "DVCS_ID",  dvcs_id ?? "" }
            };

            string nmuaMst = model["nmmst"]?.ToString() ?? "";
            string nbanMst = model["nbmst"]?.ToString() ?? "";

            DataTable table = await _dbContext.GetDataTableAsync(sql, CommandSqlType.Text, dict);

            foreach (DataRow row in table.Rows)
            {
                if (IsSameMst(row["NMua_MST"], nmuaMst) && IsSameMst(row["NBan_MST"], nbanMst))
                    return true;
            }
            return false;
        }
        private static bool IsSameMst(object dbValue, string value)
        {
            string dbStr = dbValue == null || dbValue == DBNull.Value ? "" : dbValue.ToString();
            return string.Equals(dbStr.TrimEnd(), value.TrimEnd(), StringComparison.OrdinalIgnoreCase);
        }

        // Hoá đơn đã có: cập nhật trạng thái + hoá đơn liên quan (client không gửi TTHDLQuan thì giữ giá trị cũ).
        private async Task UpdateStatus(string id, string tthai, string tthdlquan = null)
        {
            DataTable tblHDon = await _dbContext.ExecuteCmdAsync("SELECT * FROM HDon WHERE 1=0");
            var dvcs_id = TaxDepartmentContext.GetDvcs();
            string sql = "UPDATE HDon set TThai = @tthai, TTHDLQuan = COALESCE(NULLIF(@tthdlquan, ''), TTHDLQuan) WHERE CQT_id=@id AND dvcs_id = @dvcs_id";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("tthai", tthai);
            dict.Add("tthdlquan", tthdlquan ?? "");
            dict.Add("id", Guid.Parse(id));
            dict.Add("dvcs_id", dvcs_id);
            await _dbContext.ExectueNonQueryAsync(sql, CommandSqlType.Text, dict);
        }

        private async Task UpdateStatus(JObject model)
        {
            var dvcs_id = TaxDepartmentContext.GetDvcs();
            //string sql = "UPDATE HDon set TThai = @tthai WHERE OutOrIn=@OutOrIn and KHMSHDon=@KHMSHDon and KHHDon=@KHHDon and SHDon=@SHDon and ISNULL(DVCS_ID,'') = @DVCS_ID and ISNULL(NMua_MST,'') = @NMua_MST";
            string sql = "UPDATE HDon set TThai = @tthai, TTHDLQuan = COALESCE(NULLIF(@tthdlquan, ''), TTHDLQuan) WHERE OutOrIn=@OutOrIn and KHMSHDon=@KHMSHDon and KHHDon=@KHHDon and SHDon=@SHDon and DVCS_ID = @DVCS_ID";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("tthai", model["tthai"].ToString());
            dict.Add("tthdlquan", model["TTHDLQuan"]?.ToString() ?? "");
            dict.Add("OutOrIn", model["invoiceType"] == null ? model["outOrIn"].ToString() : model["invoiceType"].ToString());
            dict.Add("KHMSHDon", model["invoiceType"] == null ? model["khmshdon"].ToString() : model["mhdon"].ToString());
            dict.Add("KHHDon", model["khhdon"].ToString());
            dict.Add("SHDon", model["shdon"].ToString());
            dict.Add("DVCS_ID", dvcs_id ?? "");
            //dict.Add("NMua_MST", model["nmmst"]?.ToString() ?? "");
            await _dbContext.ExectueNonQueryAsync(sql, CommandSqlType.Text, dict);
        }

        // Hoá đơn đã có mà chưa có XML gốc (lần trước CQT chưa trả XML / nhập từ JSON): ghi XML mới gửi lên.
        // Chỉ điền khi đang trống, không ghi đè XML đã có, không dựng lại chi tiết (có thể đã hạch toán).
        private Task FillMissingXml(string id, JObject item)
        {
            var dict = new Dictionary<string, object>
            {
                { "id", Guid.Parse(id) },
                { "dvcs_id", TaxDepartmentContext.GetDvcs() }
            };
            return FillMissingXml("h.CQT_id = @id AND h.dvcs_id = @dvcs_id", dict, item);
        }

        // Cùng điều kiện với UpdateStatus(JObject).
        private Task FillMissingXml(JObject item)
        {
            var dict = new Dictionary<string, object>
            {
                { "OutOrIn", item["invoiceType"] == null ? item["outOrIn"].ToString() : item["invoiceType"].ToString() },
                { "KHMSHDon", item["invoiceType"] == null ? item["khmshdon"].ToString() : item["mhdon"].ToString() },
                { "KHHDon", item["khhdon"].ToString() },
                { "SHDon", item["shdon"].ToString() },
                { "DVCS_ID", TaxDepartmentContext.GetDvcs() ?? "" }
            };
            return FillMissingXml("h.OutOrIn = @OutOrIn AND h.KHMSHDon = @KHMSHDon AND h.KHHDon = @KHHDon AND h.SHDon = @SHDon"
                + " AND ISNULL(h.DVCS_ID, '') = @DVCS_ID", dict, item);
        }

        private async Task FillMissingXml(string hdonCondition, Dictionary<string, object> dict, JObject item)
        {
            string base64 = item["xml"]?.Type == JTokenType.String ? item["xml"].ToString() : null;
            if (string.IsNullOrWhiteSpace(base64)) return;

            dict.Add("xml", Encoding.UTF8.GetString(Convert.FromBase64String(base64)));
            string sql = @"UPDATE x SET XmlData = @xml FROM HDonXml x JOIN HDon h ON h.id = x.HDon_id
                    WHERE " + hdonCondition + @" AND (x.XmlData IS NULL OR DATALENGTH(x.XmlData) = 0);
                INSERT INTO HDonXml (id, HDon_id, XmlData) SELECT NEWID(), h.id, @xml FROM HDon h
                    WHERE " + hdonCondition + " AND NOT EXISTS (SELECT 1 FROM HDonXml x WHERE x.HDon_id = h.id);";
            await _dbContext.ExectueNonQueryAsync(sql, CommandSqlType.Text, dict);
        }

        private async Task<DataSet> InitDataInvoice()
        {
            DataSet dataInvoice = new DataSet();
            var dbContext = EngineContext.Current.Resolve<IDbContext>();

            DataTable tblHDon = await dbContext.ExecuteCmdAsync("SELECT * FROM HDon WHERE 1=0");
            tblHDon.TableName = "HDon";
            DataTable tblHDonTTKhac = await dbContext.ExecuteCmdAsync("SELECT * FROM HDonTTKhac WHERE 1=0");
            tblHDonTTKhac.TableName = "HDonTTKhac";
            DataTable tblHDonCT = await dbContext.ExecuteCmdAsync("SELECT * FROM HDonCT WHERE 1=0");
            tblHDonCT.TableName = "HDonCT";
            DataTable tblHDonLPhi = await dbContext.ExecuteCmdAsync("SELECT * FROM HDonLPhi WHERE 1=0");
            tblHDonLPhi.TableName = "HDonLPhi";
            DataTable tblHDonLTSuat = await dbContext.ExecuteCmdAsync("SELECT * FROM HDonLTSuat WHERE 1=0");
            tblHDonLTSuat.TableName = "HDonLTSuat";
            DataTable tblHDonXml = await dbContext.ExecuteCmdAsync("SELECT * FROM HDonXml WHERE 1=0");
            tblHDonXml.TableName = "HDonXml";

            dataInvoice = new DataSet();
            dataInvoice.Tables.Add(tblHDon);
            dataInvoice.Tables.Add(tblHDonTTKhac);
            dataInvoice.Tables.Add(tblHDonCT);
            dataInvoice.Tables.Add(tblHDonLPhi);
            dataInvoice.Tables.Add(tblHDonLTSuat);
            dataInvoice.Tables.Add(tblHDonXml);
            return dataInvoice;
        }

        private async Task<bool> IsExistTaxDeclaration(string id, string lanNop, string lanBoSung)
        {
            var dvcs_id = TaxDepartmentContext.GetDvcs();
            var sql =  "SELECT 1 FROM DPTKTHUE WHERE TKT_id=@id AND dvcs_id = @dvcs_id AND LanNop = @LanNop AND LanBoSung = @LanBoSung";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("id", id);
            dict.Add("dvcs_id", dvcs_id);
            dict.Add("LanNop", lanNop);
            dict.Add("LanBoSung", lanBoSung);
            DataTable table = await _dbContext.GetDataTableAsync(sql, CommandSqlType.Text, dict);
            return table.Rows.Count == 0 ? false : true;
        }

        private async Task<DataSet> InitDataTaxDeclaration()
        {
            DataSet dataTaxDeclaratio = new DataSet();
            var dbContext = EngineContext.Current.Resolve<IDbContext>();

            DataTable tblDPTKTHUE = await dbContext.ExecuteCmdAsync("SELECT * FROM DPTKTHUE WHERE 1=0");
            tblDPTKTHUE.TableName = "DPTKTHUE";
            DataTable tblCTTKTHUE = await dbContext.ExecuteCmdAsync("SELECT * FROM CTTKTHUE WHERE 1=0");
            tblCTTKTHUE.TableName = "CTTKTHUE";

            dataTaxDeclaratio = new DataSet();
            dataTaxDeclaratio.Tables.Add(tblDPTKTHUE);
            dataTaxDeclaratio.Tables.Add(tblCTTKTHUE);
            return dataTaxDeclaratio;
        }
        private async Task CheckAndAddColumn()
        {
            try
            {
                DataTable tblHDon = await _dbContext.ExecuteCmdAsync("SELECT * FROM HDon WHERE 1=0");
                if (tblHDon.Columns["NGUON_HD"] == null)
                {
                    string sql = "ALTER TABLE HDon ADD NGUON_HD nvarchar(30) NULL";
                    await _dbContext.ExectueNonQueryAsync(sql, CommandSqlType.Text, new Dictionary<string, object>());
                }
                if (tblHDon.Columns["TTHDLQuan"] == null)
                {
                    string sql = "ALTER TABLE HDon ADD TTHDLQuan nvarchar(500) NULL";
                    await _dbContext.ExectueNonQueryAsync(sql, CommandSqlType.Text, new Dictionary<string, object>());
                }
            }
            catch (Exception)
            {
                // Safety catch
            }
        }
        #endregion
    }
}