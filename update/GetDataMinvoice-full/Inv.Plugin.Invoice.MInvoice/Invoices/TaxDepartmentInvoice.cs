using Inv.Core;
using Inv.Core.Infrastructure;
using Inv.Data;
using Inv.Plugin.Invoice.MInvoice.Services;
using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Data;
using System.Data.SqlClient;
using System.Globalization;
using System.Net;
using System.Reflection.Emit;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Web.UI.WebControls;
using System.Xml;
using System.Xml.Linq;

namespace Inv.Plugin.Invoice.MInvoice.Invoices
{
    public class TaxDepartmentInvoice
    {
        private const string URL_HOST = "https://hoadondientu.gdt.gov.vn:30000";
        private const string URL_LOGIN = URL_HOST + "/security-taxpayer/authenticate";
        private const string URL_CAPTCHA = URL_HOST + "/captcha";
        private const string URL_QUERY_PURCHASE_INVOICE = URL_HOST + "/query/invoices/purchase";
        private const string URL_QUERY_SOLD_INVOICE = URL_HOST + "/query/invoices/sold";
        private const string URL_EXPORT_XML = URL_HOST + "/query/invoices/export-xml";
        private const string CONTENT_TYPE = "application/json";
        private const string USER_AGENT = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/110.0.0.0 Safari/537.36 Edg/110.0.1587.63";
        public DataSet DataInvoice;
        public DataSet DataTaxDeclaration;
        private CultureInfo culture = new CultureInfo("en-US");
        public string Token { get; set; }
        public int OutOrIn { get; set; }
        public string NguonHDon { get; set; }
        public string TTHDLQuan { get; set; }
        public TaxDepartmentInvoice()
        {
            culture = new CultureInfo("en-US");
            ServicePointManager.SecurityProtocol = SecurityProtocolType.Tls
                        | SecurityProtocolType.Tls11
                        | SecurityProtocolType.Tls12
                        | SecurityProtocolType.Ssl3;
        }
        public async Task<string> GetCaptcha()
        {
            var client = this.GetWebClient();
            return await client.DownloadStringTaskAsync(URL_CAPTCHA);
        }
        public async Task<string> Login(string username, string pass, string cvalue, string ckey)
        {
            var client = this.GetWebClient();

            var obj = new JObject();
            obj.Add("username", username);
            obj.Add("password", pass);
            obj.Add("cvalue", cvalue);
            obj.Add("ckey", ckey);

            string response = await client.UploadStringTaskAsync(URL_LOGIN, obj.ToString());
            var result = JObject.Parse(response);
            return result["token"].ToString();
        }
        public async Task<JObject> QueryInvoice(DateTime fromDate,DateTime toDate,int typeInvoice,string state=null)
        {
            var client = this.GetWebClient();
            client.Headers.Add(HttpRequestHeader.Authorization, "Bearer " + this.Token);
            string queryParam = "?sort=tdlap:desc,khmshdon:asc,shdon:desc&size=15&search=tdlap=ge={0:dd/MM/yyyy}T00:00:00;tdlap=le={1:dd/MM/yyyy}T23:59:59;ttxly==5";
            string query = typeInvoice == 1 ? URL_QUERY_PURCHASE_INVOICE : URL_QUERY_SOLD_INVOICE;
            string url = query + string.Format(queryParam, fromDate, toDate);
            if (!string.IsNullOrEmpty(state))
            {
                url = url + "&state=" + state;
            }
            string response = await client.DownloadStringTaskAsync(url);
            return JObject.Parse(response);
        }
        public async Task<byte[]> ExportXml(string mst,string khhdon,string shdon,string khmshdon)
        {
            var client = this.GetWebClient();
            client.Headers.Add(HttpRequestHeader.Authorization, "Bearer " + this.Token);
            string queryParam = "?nbmst={0}&khhdon={1}&shdon={2}&khmshdon={3}";
            string url = URL_EXPORT_XML + string.Format(queryParam, mst, khhdon, shdon, khmshdon);
            byte[] bytes = await client.DownloadDataTaskAsync(url);
            return bytes;
        }
        public async Task ImportDataXml(string xml, string tthai, string id=null)
        {
            await this.InitDataInvoice();
            var table = this.DataInvoice.Tables["HDon"];
            this.ClearDataInvoice();
            XmlDocument doc = new XmlDocument();
            doc.LoadXml(xml);
            Guid hdonId = string.IsNullOrEmpty(id) ? Guid.NewGuid() : Guid.Parse(id);
            Guid thueId = hdonId;
            if (table.Columns["CQT_id"] != null)
            {
                hdonId = Guid.NewGuid();
            }
            this.ReadXmlTTChung(doc, hdonId, thueId, tthai);
            this.ReadXmlTTKhac(doc, hdonId);
            this.ReadXmlNBan(doc);
            this.ReadXmlNMua(doc);
            this.ReadXmlDSHHDVu(doc,hdonId);
            this.ReadXmlTHTTLTSuat(doc, hdonId);
            this.ReadXmlDSLPhi(doc, hdonId);
            this.ReadXmlTToan(doc);
            this.ReadHDonXml(xml, hdonId);
        }

        public async Task ImportJsonData(JObject item, string xml, string tthai, string id = null)
        {
            await this.InitDataInvoice();
            var table = this.DataInvoice.Tables["HDon"];
            this.ClearDataInvoice();
            Guid hdonId = string.IsNullOrEmpty(id) ? Guid.NewGuid() : Guid.Parse(id);
            Guid thueId = hdonId;
            if (table.Columns["CQT_id"] != null)
            {
                hdonId = Guid.NewGuid();
            }
            if (!string.IsNullOrEmpty(xml))
            {
                XmlDocument doc = new XmlDocument();
                doc.LoadXml(xml);
                this.ReadXmlTTChung(doc, hdonId, thueId, tthai);
                this.ReadXmlTTKhac(doc, hdonId);
                this.ReadXmlNBan(doc);
                this.ReadXmlNMua(doc);
                this.ReadXmlDSHHDVu(doc, hdonId);
                this.ReadXmlTHTTLTSuat(doc, hdonId);
                this.ReadXmlDSLPhi(doc, hdonId);
                this.ReadXmlTToan(doc);
                this.ReadHDonXml(xml, hdonId);
            }
            else
            {
                this.ReadJsonTChung(item, hdonId, thueId, tthai);
                this.ReadJsonTTKhac(item, hdonId);
                this.ReadJsonDSHHDVu(item, hdonId);
                this.ReadJsonTHTTLTSuat(item, hdonId);
                this.ReadJsonDSLPhi(item, hdonId);
                this.ReadHDonXml(null, hdonId);
            }
        }

        public async Task ImportTaxDeclaration(JObject item, string xml)
        {
            await this.InitDataTaxDeclaration();
            var tableDP = this.DataTaxDeclaration.Tables["DPTKTHUE"];
            var tableCT = this.DataTaxDeclaration.Tables["CTTKTHUE"];
            this.ClearDataTaxDeclaration();
            Guid DPTKTHUE_id = Guid.NewGuid();
            string TKT_id = item["id"].ToString();
            XNamespace ns = "http://kekhaithue.gdt.gov.vn/TKhaiThue";
            XmlDocument doc = new XmlDocument();
            doc.LoadXml(xml);
            // Tạo namespace manager
            XmlNamespaceManager nsmgr = new XmlNamespaceManager(doc.NameTable);
            nsmgr.AddNamespace("ns", "http://kekhaithue.gdt.gov.vn/TKhaiThue");
            string[] formatDateTime = { "dd/MM/yyyy HH:mm:ss", "dd/MM/yyyy HH:mm" };
            string formatDate = "dd/MM/yyyy";
            CultureInfo provider = CultureInfo.InvariantCulture;
            XmlNode kyKKhaiTuNgayNode = doc.SelectSingleNode("//ns:kyKKhaiTuNgay", nsmgr);
            XmlNode kyKKhaiDenNgayNode = doc.SelectSingleNode("//ns:kyKKhaiDenNgay", nsmgr);
            if (tableDP.Rows.Count == 0)
            {
                DataRow rowDP = tableDP.NewRow();
                rowDP["id"] = DPTKTHUE_id;
                rowDP["TKT_id"] = TKT_id;
                rowDP["ToKhai"] = item["ToKhai"];
                rowDP["Ky"] = item["Ky"];
                rowDP["LoaiTK"] = item["LoaiTK"];
                rowDP["LanNop"] = item["LanNop"];
                rowDP["LanBoSung"] = item["LanBoSung"];
                rowDP["NgayNop"] = DateTime.ParseExact(item["NgayNop"].ToString(), formatDateTime, provider, DateTimeStyles.None);
                rowDP["NoiNop"] = item["NoiNop"];
                rowDP["TrangThai"] = item["TrangThai"];
                rowDP["TrangThaiDoiChieu"] = "Chưa đối chiếu";
                rowDP["TuNgay"] = DateTime.ParseExact(kyKKhaiTuNgayNode.InnerText, formatDate, provider);
                rowDP["DenNgay"] = DateTime.ParseExact(kyKKhaiDenNgayNode.InnerText, formatDate, provider);
                rowDP["DVCS_ID"] = TaxDepartmentContext.GetDvcs();
                tableDP.Rows.Add(rowDP);
            }

            var ct21Node = doc.SelectSingleNode("//ns:ct21", nsmgr);
            decimal tien = 0;

            if (ct21Node != null && !string.IsNullOrWhiteSpace(ct21Node.InnerText))
            {
                decimal.TryParse(ct21Node.InnerText, out tien);
            }

            DataRow rowCT21 = tableCT.NewRow();
            rowCT21["id"] = Guid.NewGuid();
            rowCT21["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT21["MA_SO"] = "[21]";
            rowCT21["TIEN"] = tien;
            tableCT.Rows.Add(rowCT21);


            DataRow rowCT22 = tableCT.NewRow();
            rowCT22["id"] = Guid.NewGuid();
            rowCT22["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT22["MA_SO"] = "[22]";
            rowCT22["TIEN"] = doc.SelectSingleNode("//ns:ct22", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT22);

            DataRow rowCT23 = tableCT.NewRow();
            rowCT23["id"] = Guid.NewGuid();
            rowCT23["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT23["MA_SO"] = "[23]";
            rowCT23["TIEN"] = doc.SelectSingleNode("//ns:ct23", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT23);

            DataRow rowCT24 = tableCT.NewRow();
            rowCT24["id"] = Guid.NewGuid();
            rowCT24["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT24["MA_SO"] = "[24]";
            rowCT24["TIEN"] = doc.SelectSingleNode("//ns:ct24", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT24);

            DataRow rowCT23a = tableCT.NewRow();
            rowCT23a["id"] = Guid.NewGuid();
            rowCT23a["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT23a["MA_SO"] = "[23a]";
            rowCT23a["TIEN"] = doc.SelectSingleNode("//ns:ct23a", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT23a);

            DataRow rowCT24a = tableCT.NewRow();
            rowCT24a["id"] = Guid.NewGuid();
            rowCT24a["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT24a["MA_SO"] = "[24a]";
            rowCT24a["TIEN"] = doc.SelectSingleNode("//ns:ct24a", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT24a);

            DataRow rowCT25 = tableCT.NewRow();
            rowCT25["id"] = Guid.NewGuid();
            rowCT25["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT25["MA_SO"] = "[25]";
            rowCT25["TIEN"] = doc.SelectSingleNode("//ns:ct25", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT25);

            DataRow rowCT26 = tableCT.NewRow();
            rowCT26["id"] = Guid.NewGuid();
            rowCT26["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT26["MA_SO"] = "[26]";
            rowCT26["TIEN"] = doc.SelectSingleNode("//ns:ct26", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT26);

            DataRow rowCT27 = tableCT.NewRow();
            rowCT27["id"] = Guid.NewGuid();
            rowCT27["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT27["MA_SO"] = "[27]";
            rowCT27["TIEN"] = doc.SelectSingleNode("//ns:ct27", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT27);

            DataRow rowCT28 = tableCT.NewRow();
            rowCT28["id"] = Guid.NewGuid();
            rowCT28["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT28["MA_SO"] = "[28]";
            rowCT28["TIEN"] = doc.SelectSingleNode("//ns:ct28", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT28);

            DataRow rowCT29 = tableCT.NewRow();
            rowCT29["id"] = Guid.NewGuid();
            rowCT29["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT29["MA_SO"] = "[29]";
            rowCT29["TIEN"] = doc.SelectSingleNode("//ns:ct29", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT29);

            DataRow rowCT30 = tableCT.NewRow();
            rowCT30["id"] = Guid.NewGuid();
            rowCT30["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT30["MA_SO"] = "[30]";
            rowCT30["TIEN"] = doc.SelectSingleNode("//ns:ct30", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT30);

            DataRow rowCT31 = tableCT.NewRow();
            rowCT31["id"] = Guid.NewGuid();
            rowCT31["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT31["MA_SO"] = "[31]";
            rowCT31["TIEN"] = doc.SelectSingleNode("//ns:ct31", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT31);

            DataRow rowCT32 = tableCT.NewRow();
            rowCT32["id"] = Guid.NewGuid();
            rowCT32["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT32["MA_SO"] = "[32]";
            rowCT32["TIEN"] = doc.SelectSingleNode("//ns:ct32", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT32);

            DataRow rowCT32a = tableCT.NewRow();
            rowCT32a["id"] = Guid.NewGuid();
            rowCT32a["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT32a["MA_SO"] = "[32a]";
            rowCT32a["TIEN"] = doc.SelectSingleNode("//ns:ct32a", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT32a);

            DataRow rowCT33 = tableCT.NewRow();
            rowCT33["id"] = Guid.NewGuid();
            rowCT33["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT33["MA_SO"] = "[33]";
            rowCT33["TIEN"] = doc.SelectSingleNode("//ns:ct33", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT33);

            DataRow rowCT34 = tableCT.NewRow();
            rowCT34["id"] = Guid.NewGuid();
            rowCT34["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT34["MA_SO"] = "[34]";
            rowCT34["TIEN"] = doc.SelectSingleNode("//ns:ct34", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT34);

            DataRow rowCT35 = tableCT.NewRow();
            rowCT35["id"] = Guid.NewGuid();
            rowCT35["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT35["MA_SO"] = "[35]";
            rowCT35["TIEN"] = doc.SelectSingleNode("//ns:ct35", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT35);

            DataRow rowCT36 = tableCT.NewRow();
            rowCT36["id"] = Guid.NewGuid();
            rowCT36["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT36["MA_SO"] = "[36]";
            rowCT36["TIEN"] = doc.SelectSingleNode("//ns:ct36", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT36);

            DataRow rowCT37 = tableCT.NewRow();
            rowCT37["id"] = Guid.NewGuid();
            rowCT37["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT37["MA_SO"] = "[37]";
            rowCT37["TIEN"] = doc.SelectSingleNode("//ns:ct37", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT37);

            DataRow rowCT38 = tableCT.NewRow();
            rowCT38["id"] = Guid.NewGuid();
            rowCT38["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT38["MA_SO"] = "[38]";
            rowCT38["TIEN"] = doc.SelectSingleNode("//ns:ct38", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT38);

            DataRow rowCT39a = tableCT.NewRow();
            rowCT39a["id"] = Guid.NewGuid();
            rowCT39a["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT39a["MA_SO"] = "[39a]";
            rowCT39a["TIEN"] = doc.SelectSingleNode("//ns:ct39a", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT39a);


            DataRow rowCT40 = tableCT.NewRow();
            rowCT40["id"] = Guid.NewGuid();
            rowCT40["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT40["MA_SO"] = "[40]";
            rowCT40["TIEN"] = doc.SelectSingleNode("//ns:ct40", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT40);

            DataRow rowCT40a = tableCT.NewRow();
            rowCT40a["id"] = Guid.NewGuid();
            rowCT40a["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT40a["MA_SO"] = "[40a]";
            rowCT40a["TIEN"] = doc.SelectSingleNode("//ns:ct40a", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT40a);

            DataRow rowCT40b = tableCT.NewRow();
            rowCT40b["id"] = Guid.NewGuid();
            rowCT40b["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT40b["MA_SO"] = "[40b]";
            rowCT40b["TIEN"] = doc.SelectSingleNode("//ns:ct40b", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT40b);

            DataRow rowCT41 = tableCT.NewRow();
            rowCT41["id"] = Guid.NewGuid();
            rowCT41["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT41["MA_SO"] = "[41]";
            rowCT41["TIEN"] = doc.SelectSingleNode("//ns:ct41", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT41);

            DataRow rowCT42 = tableCT.NewRow();
            rowCT42["id"] = Guid.NewGuid();
            rowCT42["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT42["MA_SO"] = "[42]";
            rowCT42["TIEN"] = doc.SelectSingleNode("//ns:ct42", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT42);

            DataRow rowCT43 = tableCT.NewRow();
            rowCT43["id"] = Guid.NewGuid();
            rowCT43["DPTKTHUE_id"] = DPTKTHUE_id;
            rowCT43["MA_SO"] = "[43]";
            rowCT43["TIEN"] = doc.SelectSingleNode("//ns:ct43", nsmgr).InnerText;
            tableCT.Rows.Add(rowCT43);
        }

        public async Task<JObject> CheckIsExistImportDataXml(string xml)
        {
            var dbContext = EngineContext.Current.Resolve<IDbContext>();
            XmlDocument doc = new XmlDocument();
            doc.LoadXml(xml);
            var KHHDon = doc.SelectSingleNode("/HDon/DLHDon/TTChung/KHHDon").InnerText;
            var SHDon = doc.SelectSingleNode("/HDon/DLHDon/TTChung/SHDon").InnerText;
            var NBan_MST = doc.SelectSingleNode("/HDon/DLHDon/NDHDon/NBan/MST").InnerText;

            var dvcs_id = TaxDepartmentContext.GetDvcs();
            string sql = "SELECT 1 FROM HDon WHERE KHHDon=@KHHDon and SHDon=@SHDon and NBan_MST=@NBan_MST and dvcs_id = @dvcs_id";
            Dictionary<string, object> dict = new Dictionary<string, object>();
            dict.Add("KHHDon", KHHDon);
            dict.Add("SHDon", SHDon);
            dict.Add("NBan_MST", NBan_MST);
            dict.Add("dvcs_id", dvcs_id);
            DataTable table = await dbContext.GetDataTableAsync(sql, CommandSqlType.Text, dict);
            var exist = table.Rows.Count == 0 ? "false" : "true";
            var res = new JObject();
            res.Add("exist", exist);
            if (exist.ToString() == "true")
            {
                res.Add("message", $"Đã tồn tại hóa đơn số {SHDon} và ký hiệu {KHHDon} trên hệ thống!");
            }
            return res;
        }
        #region Private
        private WebClient GetWebClient()
        {
            var client = new WebClient();
            client.Encoding = Encoding.UTF8;
            client.Headers.Add(HttpRequestHeader.UserAgent, USER_AGENT);
            client.Headers.Add(HttpRequestHeader.ContentType, CONTENT_TYPE);
            return client;
        }
        private async Task InitDataInvoice()
        {
            if (this.DataInvoice != null) return;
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

            this.DataInvoice = new DataSet();
            this.DataInvoice.Tables.Add(tblHDon);
            this.DataInvoice.Tables.Add(tblHDonTTKhac);
            this.DataInvoice.Tables.Add(tblHDonCT);
            this.DataInvoice.Tables.Add(tblHDonLPhi);
            this.DataInvoice.Tables.Add(tblHDonLTSuat);
            this.DataInvoice.Tables.Add(tblHDonXml);
        }

        private async Task InitDataTaxDeclaration()
        {
            if (this.DataTaxDeclaration != null) return;
            var dbContext = EngineContext.Current.Resolve<IDbContext>();

            DataTable tblDPTKTHUE = await dbContext.ExecuteCmdAsync("SELECT * FROM DPTKTHUE WHERE 1=0");
            tblDPTKTHUE.TableName = "DPTKTHUE";
            DataTable tblCTTKTHUE = await dbContext.ExecuteCmdAsync("SELECT * FROM CTTKTHUE WHERE 1=0");
            tblCTTKTHUE.TableName = "CTTKTHUE";

            this.DataTaxDeclaration = new DataSet();
            this.DataTaxDeclaration.Tables.Add(tblDPTKTHUE);
            this.DataTaxDeclaration.Tables.Add(tblCTTKTHUE);
        }

        private void ClearDataInvoice()
        {
            foreach(DataTable table in this.DataInvoice.Tables)
            {
                table.Rows.Clear();
            }
        }
        private void ClearDataTaxDeclaration()
        {
            foreach (DataTable table in this.DataTaxDeclaration.Tables)
            {
                table.Rows.Clear();
            }
        }
        private void ReadXmlTTChung(XmlDocument doc,Guid hdonId, Guid thueId, string tthai)
        {
            var table = this.DataInvoice.Tables["HDon"];
            if (table.Rows.Count == 0)
            {
                DataRow rowHDon = table.NewRow();
                if (table.Columns["CQT_id"] != null)
                {
                    rowHDon["CQT_id"] = thueId;
                }
                rowHDon["id"] = hdonId;
                rowHDon["OutOrIn"] = this.OutOrIn;
                rowHDon["TThai"] = tthai;
                rowHDon["TRANG_THAI"] = 1;
                rowHDon["NGUON_HD"] = this.NguonHDon;
                rowHDon["TTHDLQuan"] = this.TTHDLQuan;
                table.Rows.Add(rowHDon);
            }
            var nodeTTChung = doc.SelectSingleNode("/HDon/DLHDon/TTChung");
            if (nodeTTChung == null)
            {
                return;
            }
            XmlNodeList nodeList = nodeTTChung.ChildNodes;
            DataRow row = table.Rows[0];
            row.BeginEdit();
            for (int i = 0; i < nodeList.Count; i++)
            {
                var node = nodeList.Item(i);

                if (!table.Columns.Contains(node.Name))
                    continue;

                // TTHDLQuan trong XML là thẻ cha (TCHDon, LHDCLQuan, KHMSHDCLQuan, KHHDCLQuan, SHDCLQuan, NLHDCLQuan):
                // gán InnerText thì ra chuỗi nối liền "211C26TVC18042026-10-05" và ghi đè giá trị client gửi.
                // Ưu tiên giá trị client gửi; không có thì tự ghép cùng định dạng "1C26TVC-1804".
                if (node.Name == "TTHDLQuan")
                {
                    if (string.IsNullOrEmpty(this.TTHDLQuan))
                    {
                        string khhd = node["KHHDCLQuan"]?.InnerText;
                        string shd = node["SHDCLQuan"]?.InnerText;
                        if (!string.IsNullOrEmpty(khhd) && !string.IsNullOrEmpty(shd))
                            row["TTHDLQuan"] = node["KHMSHDCLQuan"]?.InnerText + khhd + "-" + shd;
                    }
                    continue;
                }

                var column = table.Columns[node.Name];

                if (column.DataType == typeof(decimal) &&
                    string.Equals(node.InnerText, "null", StringComparison.OrdinalIgnoreCase))
                {
                    row[node.Name] = 1m;
                }
                else
                {
                    row[node.Name] = this.GetValue(
                        column.DataType.Name.ToLower(),
                        node.InnerText
                    );
                }
            }
            row.EndEdit();
        }

        private void ReadJsonTChung(JObject item, Guid hdonId, Guid thueId, string tthai)
        {
            var table = this.DataInvoice.Tables["HDon"];
            if (table.Rows.Count == 0)
            {
                DataRow rowHDon = table.NewRow();
                if (table.Columns["CQT_id"] != null)
                {
                    rowHDon["CQT_id"] = thueId;
                }
                rowHDon["id"] = hdonId;
                if ((item["CheckType"]?.ToString() ?? "") != "")
                {
                    rowHDon["OutOrIn"] = item["invoiceType"].ToString();
                }
                else
                {
                    rowHDon["OutOrIn"] = this.OutOrIn;
                }
                rowHDon["TThai"] = tthai;
                rowHDon["TRANG_THAI"] = 1;
                rowHDon["NGUON_HD"] = this.NguonHDon;
                rowHDon["TTHDLQuan"] = this.TTHDLQuan;
                table.Rows.Add(rowHDon);
            }
            DataRow row = table.Rows[0];
            row.BeginEdit();
            for (int i = 0; i < table.Columns.Count; i++)
            {
                var columnName = table.Columns[i].ToString();
                // NGUON_HD lấy từ item["nguonHDon"] (gán ở trên); item không có key "nguon_hd" nên nếu không loại trừ sẽ bị ghi đè thành NULL.
                if (columnName != "id" && columnName != "CQT_id" && columnName != "OutOrIn" && columnName != "TThai" && columnName != "TRANG_THAI" && columnName != "TTHDLQuan" && columnName != "NGUON_HD")
                {
                    row[columnName] = this.GetValue(table.Columns[columnName].DataType.Name.ToLower(), item[columnName.ToLower()]?.ToString());
                }
            }
            row["NLap"] = this.GetValue(table.Columns["NLap"].DataType.Name.ToLower(), ((DateTime)item["tdlap"]).AddDays(1).ToString());
            row["HTTToan"] = this.GetValue(table.Columns["HTTToan"].DataType.Name.ToLower(), item["thtttoan"]?.ToString());
            row["NBan_Ten"] = this.GetValue(table.Columns["NBan_Ten"].DataType.Name.ToLower(), item["nbten"]?.ToString());
            row["NBan_MST"] = this.GetValue(table.Columns["NBan_MST"].DataType.Name.ToLower(), item["nbmst"]?.ToString());
            row["NBan_DChi"] = this.GetValue(table.Columns["NBan_DChi"].DataType.Name.ToLower(), item["nbdchi"]?.ToString());
            row["NBan_SDThoai"] = this.GetValue(table.Columns["NBan_SDThoai"].DataType.Name.ToLower(), item["nbsdthoai"]?.ToString());
            row["NBan_DCTDTu"] = this.GetValue(table.Columns["NBan_DCTDTu"].DataType.Name.ToLower(), item["nbdctdtu"]?.ToString());
            row["NBan_STKNHang"] = this.GetValue(table.Columns["NBan_STKNHang"].DataType.Name.ToLower(), item["nbstkhoan"]?.ToString());
            row["NBan_TNHang"] = this.GetValue(table.Columns["NBan_TNHang"].DataType.Name.ToLower(), item["nbtnhang"]?.ToString());
            row["NBan_Fax"] = this.GetValue(table.Columns["NBan_Fax"].DataType.Name.ToLower(), item["nbfax"]?.ToString());
            row["NBan_Website"] = this.GetValue(table.Columns["NBan_Website"].DataType.Name.ToLower(), item["nbwebsite"]?.ToString());
            row["NMua_Ten"] = this.GetValue(table.Columns["NMua_Ten"].DataType.Name.ToLower(), item["nmtnmua"]?.ToString() == "" ? item["nmten"]?.ToString() : item["nmtnmua"]?.ToString());
            row["NMua_MST"] = this.GetValue(table.Columns["NMua_MST"].DataType.Name.ToLower(), item["nmmst"]?.ToString());
            row["NMua_DChi"] = this.GetValue(table.Columns["NMua_DChi"].DataType.Name.ToLower(), item["nmdchi"]?.ToString());
            row["NMua_MKHang"] = this.GetValue(table.Columns["NMua_MKHang"].DataType.Name.ToLower(), item["mkhang"]?.ToString());
            row["NMua_SDThoai"] = this.GetValue(table.Columns["NMua_SDThoai"].DataType.Name.ToLower(), item["nmsdthoai"]?.ToString());
            row["NMua_DCTDTu"] = this.GetValue(table.Columns["NMua_DCTDTu"].DataType.Name.ToLower(), item["nmdctdtu"]?.ToString());
            row["NMua_HVTNMHang"] = this.GetValue(table.Columns["NMua_HVTNMHang"].DataType.Name.ToLower(), item["nmten"]?.ToString());
            row["NMua_STKNHang"] = this.GetValue(table.Columns["NMua_STKNHang"].DataType.Name.ToLower(), item["nmstkhoan"]?.ToString());
            row["NMua_TNHang"] = this.GetValue(table.Columns["NMua_TNHang"].DataType.Name.ToLower(), item["nmtnhang"]?.ToString());
            row["NMua_MST"] = this.GetValue(table.Columns["NMua_MST"].DataType.Name.ToLower(), item["nmmst"]?.ToString());
            row["KHMSHDon"] = this.GetValue(table.Columns["KHMSHDon"].DataType.Name.ToLower(), item["khmshdon"]?.ToString());
            row.EndEdit();
        }

        private void ReadXmlTTKhac(XmlDocument doc, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonTTKhac"];
            var nodeListTTKhac = doc.SelectNodes("/HDon/DLHDon/TTChung/TTKhac/TTin");
            for (int i = 0; i < nodeListTTKhac.Count; i++)
            {
                var nodeHHDVu = nodeListTTKhac.Item(i);
                var childNodes = nodeHHDVu.ChildNodes;
                if (childNodes.Count == 0) continue;

                DataRow row = table.NewRow();
                row.BeginEdit();
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                for (int j = 0; j < childNodes.Count; j++)
                {
                    var node = childNodes.Item(j);
                    string name = node.Name;
                    if (!table.Columns.Contains(name)) continue;
                    row[name] = this.GetValue(table.Columns[name].DataType.Name.ToLower(), node.InnerText);
                }
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadJsonTTKhac(JObject item, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonTTKhac"];
            var cttkhac = (JArray)item["cttkhac"];
            for (int i = 0; i < cttkhac.Count; i++)
            {
                DataRow row = table.NewRow();
                row.BeginEdit();
                for (int j = 0; j < table.Columns.Count; j++)
                {
                    var columnName = table.Columns[j].ToString();
                    if (columnName != "id")
                    {
                        row[columnName] = this.GetValue(table.Columns[columnName].DataType.Name.ToLower(), cttkhac[i][columnName.ToLower()]?.ToString());
                    }
                }
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadXmlNBan(XmlDocument doc)
        {
            var table = this.DataInvoice.Tables["HDon"];
            var nodeNBan = doc.SelectSingleNode("/HDon/DLHDon/NDHDon/NBan");
            if (nodeNBan == null)
            {
                return;
            }
            XmlNodeList nodeList = nodeNBan.ChildNodes;
            DataRow row = table.Rows[0];
            row.BeginEdit();
            for (int i = 0; i < nodeList.Count; i++)
            {
                var node = nodeList.Item(i);
                string name = "NBan_" + node.Name;
                if (!table.Columns.Contains(name)) continue;
                row[name] = node.InnerText;
            }
            row.EndEdit();
        }
        private void ReadXmlNMua(XmlDocument doc)
        {
            var table = this.DataInvoice.Tables["HDon"];
            var nodeNMua = doc.SelectSingleNode("/HDon/DLHDon/NDHDon/NMua");
            if (nodeNMua == null)
            {
                return;
            }
            XmlNodeList nodeList = nodeNMua.ChildNodes;
            DataRow row = table.Rows[0];
            row.BeginEdit();
            for (int i = 0; i < nodeList.Count; i++)
            {
                var node = nodeList.Item(i);
                string name = "NMua_" + node.Name;
                if (!table.Columns.Contains(name)) continue;
                row[name] = node.InnerText;
            }
            if (row["NMua_Ten"].ToString() == "")
            {
                row["NMua_Ten"] = row["NMua_HVTNMHang"];
            }
            row.EndEdit();
        }

        private void ReadXmlDSHHDVu(XmlDocument doc,Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonCT"];
            var nodeListHHDVu = doc.SelectNodes("/HDon/DLHDon/NDHDon/DSHHDVu/HHDVu");
            for (int i = 0; i < nodeListHHDVu.Count; i++)
            {
                var nodeHHDVu = nodeListHHDVu.Item(i);
                var childNodes = nodeHHDVu.ChildNodes;
                if (childNodes.Count == 0) continue;

                DataRow row = table.NewRow();
                row.BeginEdit();
                var id = Guid.NewGuid();
                row["id"] = id;
                row["HDon_id"] = hdonId;
                for (int j = 0; j < childNodes.Count; j++)
                {
                    var node = childNodes.Item(j);
                    string name = node.Name;
                    if (name == "TTKhac")
                    {
                        var checkColumn = table.Columns["pt_thuettdb"];
                        if (checkColumn != null)
                        {
                            var childNodesTTkhac = node.ChildNodes;
                            row["pt_thuettdb"] = this.GetValue(table.Columns["pt_thuettdb"].DataType.Name.ToLower(), GetDataTTKhac(childNodesTTkhac, "pt_thuettdb") ?? "0");
                            row["thuettdb"] = this.GetValue(table.Columns["thuettdb"].DataType.Name.ToLower(), GetDataTTKhac(childNodesTTkhac, "thuettdb") ?? "0");
                        }
                    }
                    else
                    {
                        var checkColumn = table.Columns["pt_thuettdb"];
                        if (checkColumn != null)
                        {
                            row["pt_thuettdb"] = 0;
                            row["thuettdb"] = 0;
                        }
                    }
                    if (!table.Columns.Contains(name)) continue;
                    row[name] = this.GetValue(table.Columns[name].DataType.Name.ToLower(), node.InnerText);
                }
                row["STT"] = i;
                if (table.Columns["Date_update"] != null)
                {
                    row["Date_update"] = "2-1-1900";
                }
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadJsonDSHHDVu(JObject item, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonCT"];
            var hdhhdvu = (JArray)item["hdhhdvu"];
            for (int i = 0; i < hdhhdvu.Count; i++)
            {
                DataRow row = table.NewRow();
                row.BeginEdit();
                var id = Guid.NewGuid();
                for (int j = 0; j < table.Columns.Count; j++)
                {
                    var columnName = table.Columns[j].ToString();
                    row[columnName] = this.GetValue(table.Columns[columnName].DataType.Name.ToLower(), hdhhdvu[i][columnName.ToLower()]?.ToString());
                }
                row["THHDVu"] = this.GetValue(table.Columns["THHDVu"].DataType.Name.ToLower(), hdhhdvu[i]["ten"]?.ToString());
                var hdhhdvuTTKhac = (JArray)hdhhdvu[i]["ttkhac"];
                var checkColumn = table.Columns["pt_thuettdb"];
                if (checkColumn != null && hdhhdvuTTKhac != null)
                {
                    row["pt_thuettdb"] = this.GetValue(table.Columns["pt_thuettdb"].DataType.Name.ToLower(), GetJsonTTKhac(hdhhdvuTTKhac, "pt_thuettdb") ?? "0");
                    row["thuettdb"] = this.GetValue(table.Columns["thuettdb"].DataType.Name.ToLower(), GetJsonTTKhac(hdhhdvuTTKhac, "thuettdb") ?? "0");
                } else if (checkColumn != null && hdhhdvuTTKhac == null)
                {
                    row["pt_thuettdb"] = 0;
                    row["thuettdb"] = 0;
                }
                row["id"] = id;
                row["HDon_id"] = hdonId;
                row["TSuat"] = this.GetValue(table.Columns["TSuat"].DataType.Name.ToLower(), hdhhdvu[i]["ltsuat".ToLower()]?.ToString());
                if (table.Columns["Date_update"] != null)
                {
                    row["Date_update"] = "1-1-1900";
                }
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private string GetDataTTKhac(XmlNodeList childNode, string name)
        {
            string res = null;
            bool check = false;
            for (int i = 0; i < childNode.Count; i++)
            {
                var node = childNode.Item(i);
                var childNodeCT = node.ChildNodes;
                for (int k = 0; k < childNodeCT.Count; k++)
                {
                    var nodeCT = childNodeCT.Item(k);
                    string nameCT = nodeCT.Name;
                    if (nameCT == "TTruong" && nodeCT.InnerText == name)
                    {
                        check = true;
                    }
                    if (check && nameCT == "DLieu")
                    {
                        res = nodeCT.InnerText;
                        res = res.Replace("%", "");
                    }
                }
                check = false;
            }
            return res;
        }

        private string GetJsonTTKhac(JArray listItem, string name)
        {
            string res = null;
            for (int i = 0; i < listItem.Count; i++)
            {
                if (listItem[i]["ttruong"]?.ToString() == name)
                {
                    res = listItem[i]["dlieu"]?.ToString();
                }
            }
            return res;
        }

        private void ReadXmlTHTTLTSuat(XmlDocument doc, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonLTSuat"];
            var nodeListTHTTLTSuat = doc.SelectNodes("/HDon/DLHDon/NDHDon/TToan/THTTLTSuat/LTSuat");
            if (nodeListTHTTLTSuat.Count == 1)
            {
                var nodeLTSuat = nodeListTHTTLTSuat.Item(0);
                var childNodes = nodeLTSuat.ChildNodes;
                if (childNodes.Count == 0) return;

                DataRow row = table.NewRow();
                row.BeginEdit();
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                var nodeListTSuat = doc.SelectNodes("/HDon/DLHDon/NDHDon/TToan/THTTLTSuat/LTSuat/TSuat");
                row["TSuat"] = this.GetValue(table.Columns["TSuat"].DataType.Name.ToLower(), nodeListTSuat.Item(0)?.InnerText ?? "0");
                var nodeListTgTCThue = doc.SelectNodes("/HDon/DLHDon/NDHDon/TToan/TgTCThue");
                var nodeListTgTThue = doc.SelectNodes("/HDon/DLHDon/NDHDon/TToan/TgTThue");
                row["TThue"] = this.GetValue(table.Columns["TThue"].DataType.Name.ToLower(), nodeListTgTThue.Item(0)?.InnerText ?? "0");
                row["ThTien"] = this.GetValue(table.Columns["ThTien"].DataType.Name.ToLower(), nodeListTgTCThue.Item(0)?.InnerText ?? "0");
                row.EndEdit();
                table.Rows.Add(row);
                return;
            }
            for (int i = 0; i < nodeListTHTTLTSuat.Count; i++)
            {
                var nodeLTSuat = nodeListTHTTLTSuat.Item(i);
                var childNodes = nodeLTSuat.ChildNodes;
                if (childNodes.Count == 0) continue;

                DataRow row = table.NewRow();
                row.BeginEdit();
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                for (int j = 0; j < childNodes.Count; j++)
                {
                    var node = childNodes.Item(j);
                    string name = node.Name;
                    if (!table.Columns.Contains(name)) continue;
                    row[name] = this.GetValue(table.Columns[name].DataType.Name.ToLower(), node.InnerText);
                }
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadJsonTHTTLTSuat(JObject item, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonLTSuat"];
            var thttltsuat = (JArray)item["thttltsuat"];
            if (thttltsuat.Count == 0)
            {
                var hdhhdvu = (JArray)item["hdhhdvu"];
                DataRow row = table.NewRow();
                row.BeginEdit();
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                var TSuat = hdhhdvu[0]["ltsuat"].ToString();
                if (hdhhdvu[0]["ltsuat"].ToString() == "") //Nếu không có thuế suất ở chi tiết thì không thêm
                {
                    return;
                }
                row["TSuat"] = this.GetValue(table.Columns["TSuat"].DataType.Name.ToLower(), hdhhdvu[0]["ltsuat"].ToString());
                row["TThue"] = this.GetValue(table.Columns["TThue"].DataType.Name.ToLower(), item["tgtthue"].ToString());
                row["ThTien"] = this.GetValue(table.Columns["ThTien"].DataType.Name.ToLower(), item["tgtcthue"].ToString());
                row.EndEdit();
                table.Rows.Add(row);
                return;
            }
            if (thttltsuat.Count == 1)
            {
                DataRow row = table.NewRow();
                row.BeginEdit();
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                row["TSuat"] = this.GetValue(table.Columns["TSuat"].DataType.Name.ToLower(), thttltsuat[0]["tsuat"].ToString());
                row["TThue"] = this.GetValue(table.Columns["TThue"].DataType.Name.ToLower(), item["tgtthue"].ToString());
                row["ThTien"] = this.GetValue(table.Columns["ThTien"].DataType.Name.ToLower(), item["tgtcthue"].ToString());
                row.EndEdit();
                table.Rows.Add(row);
                return;
            }
            for (int i = 0; i < thttltsuat.Count; i++)
            {
                DataRow row = table.NewRow();
                row.BeginEdit();
                for (int j = 0; j < table.Columns.Count; j++)
                {
                    var columnName = table.Columns[j].ToString();
                    if (columnName != "id")
                    {
                        row[columnName] = this.GetValue(table.Columns[columnName].DataType.Name.ToLower(), thttltsuat[i][columnName.ToLower()]?.ToString());
                    }
                }
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadXmlDSLPhi(XmlDocument doc,Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonLPhi"];
            var nodeListTHTTLTSuat = doc.SelectNodes("/HDon/DLHDon/NDHDon/TToan/DSLPhi/LPhi");
            for (int i = 0; i < nodeListTHTTLTSuat.Count; i++)
            {
                var nodeLTSuat = nodeListTHTTLTSuat.Item(i);
                var childNodes = nodeLTSuat.ChildNodes;
                if (childNodes.Count == 0) continue;

                DataRow row = table.NewRow();
                row.BeginEdit();
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                for (int j = 0; j < childNodes.Count; j++)
                {
                    var node = childNodes.Item(j);
                    string name = node.Name;
                    if (!table.Columns.Contains(name)) continue;
                    row[name] = node.InnerText == "" ? "0" : node.InnerText;
                }
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadJsonDSLPhi(JObject item, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonLPhi"];
            var thttlphi = (JArray)item["thttlphi"] ?? new JArray();
            for (int i = 0; i < thttlphi.Count; i++)
            {
                DataRow row = table.NewRow();
                row.BeginEdit();
                for (int j = 0; j < table.Columns.Count; j++)
                {
                    var columnName = table.Columns[j].ToString();
                    if (columnName != "id")
                    {
                        row[columnName] = this.GetValue(table.Columns[columnName].DataType.Name.ToLower(), thttlphi[i][columnName.ToLower()]?.ToString());
                    }
                }
                row["id"] = Guid.NewGuid();
                row["HDon_id"] = hdonId;
                row.EndEdit();
                table.Rows.Add(row);
            }
        }

        private void ReadXmlTToan(XmlDocument doc)
        {
            var table = this.DataInvoice.Tables["HDon"];
            var nodeTToan = doc.SelectSingleNode("/HDon/DLHDon/NDHDon/TToan");
            if (nodeTToan == null) return;
            XmlNodeList nodeList = nodeTToan.ChildNodes;
            DataRow row = table.Rows[0];
            row.BeginEdit();
            for (int i = 0; i < nodeList.Count; i++)
            {
                var node = nodeList.Item(i);
                string name = node.Name;
                if (!table.Columns.Contains(name)) continue;
                row[name] = this.GetValue(table.Columns[name].DataType.Name.ToLower(), node.InnerText);
            }
            row.EndEdit();
        }
        private void ReadHDonXml(string xml, Guid hdonId)
        {
            var table = this.DataInvoice.Tables["HDonXml"];
            var dataRow = table.NewRow();
            dataRow.BeginEdit();
            dataRow["id"] = Guid.NewGuid();
            dataRow["HDon_id"] = hdonId;
            dataRow["XmlData"] = xml;
            dataRow.EndEdit();
            table.Rows.Add(dataRow);
        }
        private object GetValue(string dataType,string value)
        {
            object _value = DBNull.Value;
            if (string.IsNullOrWhiteSpace(value)) return _value;

            switch (dataType)
            {
                case "decimal":
                    _value = Convert.ToDecimal(value, culture);
                    break;
                case "int32":
                    _value = Convert.ToInt32(value, culture);
                    break;
                case "datetime":
                    _value = Convert.ToDateTime(value, culture);
                    break;
                default:
                    _value = value;
                    break;
            }
            
            return _value;
        }
        #endregion
    }
}