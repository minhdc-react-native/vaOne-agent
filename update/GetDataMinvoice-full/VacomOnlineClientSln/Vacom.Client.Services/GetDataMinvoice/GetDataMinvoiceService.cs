using Newtonsoft.Json.Linq;
using Vacom.Client.Services;
using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Linq.Expressions;
using System.Net;
using System.Text;
using System.Threading.Tasks;
using Vacom.Client.Core.Constant;
using static System.Windows.Forms.VisualStyles.VisualStyleElement.StartPanel;

namespace Vacom.Client.Services.ImportTaxDatas
{
    public class GetDataMinvoiceService : BaseClientService, IGetDataService
    {
        public string Host_Minvoice { get; set; }
        public string UserName_Minvoice { get; set; }
        public string Pass_Minvoice { get; set; }
        public string TuNgay_Minvoice { get; set; }
        public string DenNgay_Minvoice { get; set; }
        public string KHieu_Minvoice { get; set; }
        public string commandName { get; set; }
        private JObject _parameters;
        private string _minvoiceToken;
        public GetDataMinvoiceService(string message, string commandName)
        {
            JObject obj = JObject.Parse(message);
            this._parameters = obj;
            JObject data = (JObject)obj["data"];
            JObject agent = (JObject)obj["agent"];
            this.Host = agent["host"].ToString();
            this.Token = agent["token"].ToString();
            this.Language = agent["lang"]?.ToString();
            this.Dvcs = agent["dvcs"]?.ToString();
            this.Nam = agent["nam"]?.ToString();
            this.User_Agent = agent["user_agent"]?.ToString();
            this.Host_Minvoice = GetRequiredValue(data, "API_NHDon").TrimEnd('/');
            this.UserName_Minvoice = GetRequiredValue(data, "USERNAME_NHDon");
            this.Pass_Minvoice = GetRequiredValue(data, "PASS_NHDon");
            this.TuNgay_Minvoice = data["fromDate"].ToString();
            this.DenNgay_Minvoice = data["toDate"].ToString();
            this.KHieu_Minvoice = data["khhdon"]?.ToString() ?? "";
            this.commandName = commandName;
        }

        #region IGetDataService Implementation

        public string ProviderName => "MInvoice";
        public string DataTypeName => LabelConstant.DATA_TYPE_INVOICE;

        public Task<bool> InitializeAsync() => Task.FromResult(true);

        public async Task<DataPageResult> GetPageAsync(DateTime fromDate, DateTime toDate, int page)
        {
            // MInvoice uses start/count pagination, not page numbers
            int start = page * 25;
            int count = 25;
            var invoices = await Task.FromResult(GetData(fromDate, toDate, start, count));
            int total = GetTotal(fromDate, toDate);

            return new DataPageResult
            {
                Items = invoices,
                HasMore = start + count < total,
                TotalCount = total
            };
        }

        public JObject MapToVacom(JObject item)
        {
            var mapped = MapItemData(item);

            string khhdon = mapped["khhdon"]?.ToString() ?? "";
            mapped["invoiceType"] = (khhdon.Length >= 5 && khhdon[3] == 'M') ? 4 : 2;
            mapped["xml"] = null;
            mapped["CheckType"] = "MInvoice";

            return mapped;
        }

        public bool ShouldInclude(JObject item)
        {
            if (item["is_success"]?.ToString() != "1") return false;

            var mapped = MapItemData(item);
            string khhdon = mapped["khhdon"]?.ToString() ?? "";
            string mhdon = mapped["mhdon"]?.ToString() ?? "";

            return khhdon.StartsWith("K") || (!string.IsNullOrEmpty(mhdon) && khhdon.StartsWith("C"));
        }

        public string GetItemDisplayName(JObject item)
        {
            string serial = item["inv_invoiceSeries"]?.ToString() ?? "";
            string number = item["inv_invoiceNumber"]?.ToString() ?? "";
            return $"{serial} - {number}";
        }

        #endregion

        public JArray GetData(DateTime fromDate, DateTime toDate, int start, int count)
        {
            string url = Host_Minvoice + ApiUrl.GET_DATA_MINVOICE_API_LOGIN;
            using (WebClient client = CreateMInvoiceClient(url))
            {
                string urlGetInvoices = Host_Minvoice + ApiUrl.GET_DATA_MINVOICE_API_GET_INVOICES;
                JObject json = new JObject();
                json.Add("tuNgay", fromDate);
                json.Add("denNgay", toDate);
                json.Add("khieu", KHieu_Minvoice);
                json.Add("start", start);
                json.Add("count", count);
                json.Add("coChiTiet", true);
                string invoicesString = client.UploadString(urlGetInvoices, json.ToString());
                JObject response = JObject.Parse(invoicesString);
                return response["data"] as JArray ?? new JArray();
            }
        }

        public int GetTotal(DateTime fromDate, DateTime toDate)
        {
            string url = Host_Minvoice + ApiUrl.GET_DATA_MINVOICE_API_LOGIN;
            using (WebClient client = CreateMInvoiceClient(url))
            {
                string urlGetInvoices = Host_Minvoice + ApiUrl.GET_DATA_MINVOICE_API_GET_INVOICES;
                JObject json = new JObject();
                json.Add("tuNgay", fromDate);
                json.Add("denNgay", toDate);
                json.Add("khieu", KHieu_Minvoice);
                json.Add("start", 0);
                json.Add("count", 1);
                string invoicesString = client.UploadString(urlGetInvoices, json.ToString());
                return JObject.Parse(invoicesString)["total"]?.Value<int>() ?? 0;
            }
        }

        public string GetToken(string url, string username, string pass)
        {
            using (WebClient client = new WebClient())
            {
                client.Encoding = Encoding.UTF8;
                client.Headers.Add(HttpRequestHeader.ContentType, "application/json");
                JObject json = new JObject();
                json.Add("userName", username);
                json.Add("password", pass);
                string res = client.UploadString(url, json.ToString());
                JObject resJson = JObject.Parse(res);
                string token = resJson["token"]?.ToString();
                if (string.IsNullOrWhiteSpace(token))
                    throw new InvalidOperationException("MInvoice không trả về token đăng nhập.");
                return token;
            }
        }

        private WebClient CreateMInvoiceClient(string loginUrl)
        {
            if (string.IsNullOrWhiteSpace(_minvoiceToken))
                _minvoiceToken = GetToken(loginUrl, UserName_Minvoice, Pass_Minvoice);

            var client = new WebClient { Encoding = Encoding.UTF8 };
            client.Headers.Add(HttpRequestHeader.ContentType, "application/json");
            client.Headers.Add(HttpRequestHeader.Authorization, "Bear " + _minvoiceToken);
            return client;
        }

        private static string GetRequiredValue(JObject obj, string propertyName)
        {
            string value = obj?[propertyName]?.ToString();
            if (string.IsNullOrWhiteSpace(value))
                throw new ArgumentException("Thiếu thông tin MInvoice: " + propertyName + ".");
            return value;
        }

        public JArray MapData(JArray invoices)
        {
            JObject dataPost = new JObject();
            JArray dataMap = new JArray();
            foreach (var itemInvoice in invoices)
            {
                if (itemInvoice["is_success"].ToString() == "1")
                {
                    JObject itemMap = new JObject();
                    itemMap.Add("id", itemInvoice["inv_invoiceAuth_id"].ToString());
                    itemMap.Add("tdlap", FormatDate(itemInvoice["inv_invoiceIssuedDate"].ToString()));
                    itemMap.Add("khhdon", itemInvoice["inv_invoiceSeries"].ToString().Substring(1));
                    itemMap.Add("mhdon", itemInvoice["inv_invoiceSeries"].ToString().Substring(0, 1));
                    itemMap.Add("shdon", itemInvoice["inv_invoiceNumber"].ToString());
                    itemMap.Add("dvtte", itemInvoice["inv_currencyCode"].ToString());
                    itemMap.Add("tgia", itemInvoice["inv_exchangeRate"].ToString());
                    itemMap.Add("nmten", itemInvoice["inv_buyerDisplayName"].ToString());
                    itemMap.Add("nmtnmua", itemInvoice["inv_buyerLegalName"].ToString());
                    itemMap.Add("nmmst", itemInvoice["inv_buyerTaxCode"].ToString());
                    itemMap.Add("nmdchi", itemInvoice["inv_buyerAddressLine"].ToString());
                    itemMap.Add("nmdctdtu", itemInvoice["inv_buyerEmail"].ToString());
                    itemMap.Add("nmstkhoan", itemInvoice["inv_buyerBankAccount"].ToString());
                    itemMap.Add("nmtnhang", itemInvoice["inv_buyerBankName"].ToString());
                    itemMap.Add("tgtttbso", itemInvoice["inv_TotalAmount"].ToString());
                    itemMap.Add("ttcktmai", itemInvoice["inv_discountAmount"].ToString());
                    itemMap.Add("tgtthue", itemInvoice["inv_vatAmount"].ToString());
                    itemMap.Add("tgtcthue", itemInvoice["inv_TotalAmountWithoutVat"].ToString());
                    switch (itemInvoice["trang_thai_hd"].ToString())
                    {
                        case "0":
                            itemMap.Add("tthai", "1");
                            break;
                        case "1":
                            itemMap.Add("tthai", "6");
                            break;
                        case "2":
                            itemMap.Add("tthai", "3");
                            break;
                        case "3":
                            itemMap.Add("tthai", "2");
                            break;
                        case "4":
                            itemMap.Add("tthai", "7");
                            break;
                        case "5":
                            itemMap.Add("tthai", "5");
                            break;
                        case "6":
                            itemMap.Add("tthai", "4");
                            break;
                        default:
                            itemMap.Add("tthai", "7");
                            break;
                    }
                    //sobaomat
                    itemMap.Add("MCCQT", itemInvoice["macqt"].ToString());
                    itemMap.Add("nbten", itemInvoice["tencuahang"].ToString());
                    itemMap.Add("nbdchi", itemInvoice["dchicuahang"].ToString());
                    JArray hdhhdvu = new JArray();
                    JArray thttltsuat = new JArray();
                    JArray itemInfoDetail = (JArray)itemInvoice["details"];
                    var ts10 = new JObject{
                        { "tsuat", "10%" },
                        { "thtien", 0 },
                        { "tthue", 0 },
                        { "gttsuat", null}
                    };
                    var ts08 = new JObject{
                        { "tsuat", "8%" },
                        { "thtien", 0 },
                        { "tthue", 0 },
                        { "gttsuat", null}
                    };
                    var ts05 = new JObject{
                        { "tsuat", "5%" },
                        { "thtien", 0 },
                        { "tthue", 0 },
                        { "gttsuat", null}
                    };
                    var ts00 = new JObject{
                        { "tsuat", "0%" },
                        { "thtien", 0 },
                        { "tthue", 0 },
                        { "gttsuat", null}
                    };
                    var tsKCT = new JObject{
                        { "tsuat", "KCT" },
                        { "thtien", 0 },
                        { "tthue", 0 },
                        { "gttsuat", null}
                    };
                    var tsKKKNT = new JObject{
                        { "tsuat", "KKKNT" },
                        { "thtien", 0 },
                        { "tthue", 0 },
                        { "gttsuat", null}
                    };
                    foreach (var itemDetail in itemInfoDetail)
                    {
                        var itemHdhhdvu = new JObject();
                        itemHdhhdvu.Add("idhdon", itemInvoice["inv_invoiceAuth_id"].ToString());
                        itemHdhhdvu.Add("id", Guid.NewGuid().ToString());
                        itemHdhhdvu.Add("tchat", itemDetail["tchat"].ToString());
                        itemHdhhdvu.Add("stt", itemDetail["stt_rec0"].ToString());
                        itemHdhhdvu.Add("mhhdvu", itemDetail["inv_itemCode"]?.ToString() ?? "");
                        itemHdhhdvu.Add("ten", itemDetail["inv_itemName"].ToString());
                        itemHdhhdvu.Add("dvtinh", itemDetail["inv_unitCode"].ToString());
                        itemHdhhdvu.Add("sluong", itemDetail["inv_quantity"].ToString());
                        itemHdhhdvu.Add("dgia", itemDetail["inv_unitPrice"].ToString());
                        itemHdhhdvu.Add("tlckhau", itemDetail["inv_discountPercentage"].ToString());
                        itemHdhhdvu.Add("stckhau", itemDetail["inv_discountAmount"].ToString());
                        itemHdhhdvu.Add("thtien", itemDetail["inv_TotalAmountWithoutVat"].ToString());
                        switch (itemDetail["ma_thue"].ToString())
                        {
                            case "10":
                                itemHdhhdvu.Add("ltsuat", "10%");
                                itemHdhhdvu.Add("tsuat", "0.1");
                                ts10["tthue"] = (decimal)ts10["tthue"] + (decimal)itemDetail["inv_vatAmount"];
                                ts10["thtien"] = (decimal)ts10["thtien"] + (decimal)itemDetail["inv_TotalAmountWithoutVat"];
                                break;
                            case "8":
                                itemHdhhdvu.Add("ltsuat", "8%");
                                itemHdhhdvu.Add("tsuat", "0.08");
                                ts08["tthue"] = (decimal)ts08["tthue"] + (decimal)itemDetail["inv_vatAmount"];
                                ts08["thtien"] = (decimal)ts08["thtien"] + (decimal)itemDetail["inv_TotalAmountWithoutVat"];
                                break;
                            case "5":
                                itemHdhhdvu.Add("ltsuat", "5%");
                                itemHdhhdvu.Add("tsuat", "0.05");
                                ts05["tthue"] = (decimal)ts05["tthue"] + (decimal)itemDetail["inv_vatAmount"];
                                ts05["thtien"] = (decimal)ts05["thtien"] + (decimal)itemDetail["inv_TotalAmountWithoutVat"];
                                break;
                            case "0":
                                itemHdhhdvu.Add("ltsuat", "0%");
                                itemHdhhdvu.Add("tsuat", "0");
                                ts00["tthue"] = (decimal)ts00["tthue"] + (decimal)itemDetail["inv_vatAmount"];
                                ts00["thtien"] = (decimal)ts00["thtien"] + (decimal)itemDetail["inv_TotalAmountWithoutVat"];
                                break;
                            case "-1":
                                itemHdhhdvu.Add("ltsuat", "KCT");
                                itemHdhhdvu.Add("tsuat", "KCT");
                                tsKCT["tthue"] = (decimal)tsKCT["tthue"] + (decimal)itemDetail["inv_vatAmount"];
                                tsKCT["thtien"] = (decimal)tsKCT["thtien"] + (decimal)itemDetail["inv_TotalAmountWithoutVat"];
                                break;
                            default:
                                itemHdhhdvu.Add("ltsuat", "KKKNT");
                                itemHdhhdvu.Add("tsuat", "KKKNT");
                                tsKKKNT["tthue"] = (decimal)tsKKKNT["tthue"] + (decimal)itemDetail["inv_vatAmount"];
                                tsKKKNT["thtien"] = (decimal)tsKKKNT["thtien"] + (decimal)itemDetail["inv_TotalAmountWithoutVat"];
                                break;
                        }
                        var ttkhac = new JArray();
                        ttkhac.Add(new JObject
                    {
                        { "ttruong", "Tiền thuế" },
                        { "kdlieu", "numeric" },
                        { "dlieu", itemDetail["inv_vatAmount"].ToString() }
                    });
                        ttkhac.Add(new JObject
                    {
                        { "ttruong", "Thành tiền có thuế" },
                        { "kdlieu", "numeric" },
                        { "dlieu", itemDetail["inv_TotalAmount"].ToString() }
                    });
                        itemHdhhdvu.Add("ttkhac", ttkhac);
                        hdhhdvu.Add(itemHdhhdvu);
                    }
                    if ((decimal)ts10["thtien"] > 0)
                    {
                        thttltsuat.Add(ts10);
                    }
                    if ((decimal)ts08["thtien"] > 0)
                    {
                        thttltsuat.Add(ts08);
                    }
                    if ((decimal)ts05["thtien"] > 0)
                    {
                        thttltsuat.Add(ts05);
                    }
                    if ((decimal)ts00["thtien"] > 0)
                    {
                        thttltsuat.Add(ts00);
                    }
                    if ((decimal)tsKCT["thtien"] > 0)
                    {
                        thttltsuat.Add(tsKCT);
                    }
                    if ((decimal)tsKKKNT["thtien"] > 0)
                    {
                        thttltsuat.Add(tsKKKNT);
                    }
                    itemMap.Add("hdhhdvu", hdhhdvu);
                    itemMap.Add("thttltsuat", thttltsuat);
                    itemMap.Add("cttkhac", new JArray());
                    itemMap.Add("thttlphi", new JArray());
                    itemMap.Add("outOrIn", 2);
                    dataMap.Add(itemMap);
                }
            }
            dataPost.Add("data", dataMap);
            return dataMap;
        }

        public JObject MapItemData(JObject itemInvoice)
        {
            JObject itemMap = new JObject();
            itemMap.Add("id", itemInvoice["inv_invoiceAuth_id"].ToString());
            itemMap.Add("tdlap", FormatDate(itemInvoice["inv_invoiceIssuedDate"].ToString()));
            itemMap.Add("khhdon", itemInvoice["inv_invoiceSeries"].ToString().Substring(1));
            itemMap.Add("mhdon", itemInvoice["inv_invoiceSeries"].ToString().Substring(0, 1));
            itemMap.Add("shdon", itemInvoice["inv_invoiceNumber"].ToString());
            itemMap.Add("dvtte", itemInvoice["inv_currencyCode"].ToString());
            itemMap.Add("tgia", itemInvoice["inv_exchangeRate"].ToString());
            itemMap.Add("nmten", (itemInvoice["inv_buyerDisplayName"] == null || itemInvoice["inv_buyerDisplayName"].ToString() == "" ? itemInvoice["inv_buyerLegalName"].ToString() : itemInvoice["inv_buyerDisplayName"].ToString()));
            itemMap.Add("nmtnmua", itemInvoice["inv_buyerLegalName"].ToString());
            itemMap.Add("nmmst", itemInvoice["inv_buyerTaxCode"].ToString());
            itemMap.Add("nmdchi", itemInvoice["inv_buyerAddressLine"].ToString());
            itemMap.Add("nmdctdtu", itemInvoice["inv_buyerEmail"].ToString());
            itemMap.Add("nmstkhoan", itemInvoice["inv_buyerBankAccount"].ToString());
            itemMap.Add("nmtnhang", itemInvoice["inv_buyerBankName"].ToString());
            itemMap.Add("tgtttbso", itemInvoice["inv_TotalAmount"].ToString());
            itemMap.Add("ttcktmai", itemInvoice["inv_discountAmount"].ToString());
            itemMap.Add("tgtthue", itemInvoice["inv_vatAmount"]?.ToString() ?? "0");
            itemMap.Add("tgtcthue", itemInvoice["inv_TotalAmountWithoutVat"]?.ToString() ?? "0");
            itemMap.Add("mkhang", itemInvoice["ma_dt"]?.ToString());
            switch (itemInvoice["trang_thai_hd"].ToString())
            {
                case "0":
                    itemMap.Add("tthai", "1");
                    break;
                case "1":
                    itemMap.Add("tthai", "6");
                    break;
                case "2":
                    itemMap.Add("tthai", "3");
                    break;
                case "3":
                    itemMap.Add("tthai", "2");
                    break;
                case "4":
                    itemMap.Add("tthai", "7");
                    break;
                case "5":
                    itemMap.Add("tthai", "5");
                    break;
                case "6":
                    itemMap.Add("tthai", "4");
                    break;
                default:
                    itemMap.Add("tthai", "7");
                    break;
            }
            //sobaomat
            itemMap.Add("MCCQT", itemInvoice["macqt"].ToString());
            itemMap.Add("nbten", itemInvoice["tencuahang"]?.ToString() ?? "");
            itemMap.Add("nbdchi", itemInvoice["dchicuahang"]?.ToString() ?? "");
            JArray hdhhdvu = new JArray();
            JArray thttltsuat = new JArray();
            JArray itemInfoDetail = (JArray)itemInvoice["details"];
            var ts10 = new JObject{
                { "tsuat", "10%" },
                { "thtien", 0 },
                { "tthue", 0 },
                { "gttsuat", null}
            };
            var ts08 = new JObject{
                { "tsuat", "8%" },
                { "thtien", 0 },
                { "tthue", 0 },
                { "gttsuat", null}
            };
            var ts05 = new JObject{
                { "tsuat", "5%" },
                { "thtien", 0 },
                { "tthue", 0 },
                { "gttsuat", null}
            };
            var ts00 = new JObject{
                { "tsuat", "0%" },
                { "thtien", 0 },
                { "tthue", 0 },
                { "gttsuat", null}
            };
            var tsKCT = new JObject{
                { "tsuat", "KCT" },
                { "thtien", 0 },
                { "tthue", 0 },
                { "gttsuat", null}
            };
            var tsKKKNT = new JObject{
                { "tsuat", "KKKNT" },
                { "thtien", 0 },
                { "tthue", 0 },
                { "gttsuat", null}
            };
            foreach (var itemDetail in itemInfoDetail)
            {
                var itemHdhhdvu = new JObject();
                itemHdhhdvu.Add("idhdon", itemInvoice["inv_invoiceAuth_id"].ToString());
                itemHdhhdvu.Add("id", Guid.NewGuid().ToString());
                itemHdhhdvu.Add("tchat", itemDetail["tchat"].ToString());
                itemHdhhdvu.Add("stt", itemDetail["stt_rec0"].ToString());
                itemHdhhdvu.Add("mhhdvu", itemDetail["inv_itemCode"]?.ToString() ?? "");
                itemHdhhdvu.Add("ten", itemDetail["inv_itemName"].ToString());
                itemHdhhdvu.Add("dvtinh", itemDetail["inv_unitCode"].ToString());
                itemHdhhdvu.Add("sluong", itemDetail["inv_quantity"] ?? "0");
                itemHdhhdvu.Add("dgia", itemDetail["inv_unitPrice"] ?? "0");
                itemHdhhdvu.Add("tlckhau", itemDetail["inv_discountPercentage"].ToString());
                itemHdhhdvu.Add("stckhau", itemDetail["inv_discountAmount"].ToString());
                itemHdhhdvu.Add("thtien", itemDetail["inv_TotalAmountWithoutVat"].ToString());
                switch (itemDetail["ma_thue"]?.ToString())
                {
                    case "10":
                        itemHdhhdvu.Add("ltsuat", "10%");
                        itemHdhhdvu.Add("tsuat", "0.1");
                        ts10["tthue"] = ToDecimal(ts10["tthue"]) + ToDecimal(itemDetail["inv_vatAmount"]);
                        ts10["thtien"] = ToDecimal(ts10["thtien"]) + ToDecimal(itemDetail["inv_TotalAmountWithoutVat"]);
                        break;

                    case "8":
                        itemHdhhdvu.Add("ltsuat", "8%");
                        itemHdhhdvu.Add("tsuat", "0.08");
                        ts08["tthue"] = ToDecimal(ts08["tthue"]) + ToDecimal(itemDetail["inv_vatAmount"]);
                        ts08["thtien"] = ToDecimal(ts08["thtien"]) + ToDecimal(itemDetail["inv_TotalAmountWithoutVat"]);
                        break;

                    case "5":
                        itemHdhhdvu.Add("ltsuat", "5%");
                        itemHdhhdvu.Add("tsuat", "0.05");
                        ts05["tthue"] = ToDecimal(ts05["tthue"]) + ToDecimal(itemDetail["inv_vatAmount"]);
                        ts05["thtien"] = ToDecimal(ts05["thtien"]) + ToDecimal(itemDetail["inv_TotalAmountWithoutVat"]);
                        break;

                    case "0":
                        itemHdhhdvu.Add("ltsuat", "0%");
                        itemHdhhdvu.Add("tsuat", "0");
                        ts00["tthue"] = ToDecimal(ts00["tthue"]) + ToDecimal(itemDetail["inv_vatAmount"]);
                        ts00["thtien"] = ToDecimal(ts00["thtien"]) + ToDecimal(itemDetail["inv_TotalAmountWithoutVat"]);
                        break;

                    case "-1":
                        itemHdhhdvu.Add("ltsuat", "KCT");
                        itemHdhhdvu.Add("tsuat", "KCT");
                        tsKCT["tthue"] = ToDecimal(tsKCT["tthue"]) + ToDecimal(itemDetail["inv_vatAmount"]);
                        tsKCT["thtien"] = ToDecimal(tsKCT["thtien"]) + ToDecimal(itemDetail["inv_TotalAmountWithoutVat"]);
                        break;

                    default:
                        itemHdhhdvu.Add("ltsuat", "KKKNT");
                        itemHdhhdvu.Add("tsuat", "KKKNT");
                        tsKKKNT["tthue"] = ToDecimal(tsKKKNT["tthue"]) + ToDecimal(itemDetail["inv_vatAmount"]);
                        tsKKKNT["thtien"] = ToDecimal(tsKKKNT["thtien"]) + ToDecimal(itemDetail["inv_TotalAmountWithoutVat"]);
                        break;
                }

                var ttkhac = new JArray();
                ttkhac.Add(new JObject
            {
                { "ttruong", "Tiền thuế" },
                { "kdlieu", "numeric" },
                { "dlieu", itemDetail["inv_vatAmount"]?.ToString() ?? "0" }
            });
                ttkhac.Add(new JObject
            {
                { "ttruong", "Thành tiền có thuế" },
                { "kdlieu", "numeric" },
                { "dlieu", itemDetail["inv_TotalAmount"]?.ToString() ?? itemDetail["inv_TotalAmountWithoutVat"]?.ToString() ?? "0" }
            });
                itemHdhhdvu.Add("ttkhac", ttkhac);
                hdhhdvu.Add(itemHdhhdvu);
            }
            if ((decimal)ts10["thtien"] > 0)
            {
                thttltsuat.Add(ts10);
            }
            if ((decimal)ts08["thtien"] > 0)
            {
                thttltsuat.Add(ts08);
            }
            if ((decimal)ts05["thtien"] > 0)
            {
                thttltsuat.Add(ts05);
            }
            if ((decimal)ts00["thtien"] > 0)
            {
                thttltsuat.Add(ts00);
            }
            if ((decimal)tsKCT["thtien"] > 0)
            {
                thttltsuat.Add(tsKCT);
            }
            if ((decimal)tsKKKNT["thtien"] > 0)
            {
                thttltsuat.Add(tsKKKNT);
            }
            itemMap.Add("hdhhdvu", hdhhdvu);
            itemMap.Add("thttltsuat", thttltsuat);
            itemMap.Add("cttkhac", new JArray());
            itemMap.Add("thttlphi", new JArray());
            itemMap.Add("outOrIn", 2);
            return itemMap;
        }


        public void Import(JObject postData)
        {
            if (postData["data"] is JArray data)
            {
                foreach (JObject item in data)
                {
                    item["nguonHDon"] = "Minvoice";
                }
            }
            JObject agent = (JObject)this._parameters["agent"];
            string app = agent["app"]?.ToString();
            using (WebClient client = new WebClient())
            {
                string url = "";
                client.Encoding = Encoding.UTF8;
                client.Headers.Add(HttpRequestHeader.ContentType, MimeType.APPLICATION_JSON);

                if (app == "VacomMart")
                {
                    string token = agent["token"].ToString();
                    client.Headers.Add(HttpRequestHeader.Authorization, "Bearer " + token);
                    url = agent["host"].ToString() + ApiUrl.VACOM_MART_IMPORT_TAX_JSON_DATA;
                }
                else
                {
                    string nam = agent["nam"].ToString();
                    string dvcs = agent["dvcs"].ToString();
                    string lang = agent["lang"].ToString();
                    string token = agent["token"].ToString() + ";" + dvcs + ";" + nam + ";" + lang;
                    client.Headers.Add(HttpRequestHeader.Authorization, token);
                    client.Headers.Add(HttpRequestHeader.UserAgent, agent["user_agent"].ToString());
                    url = agent["host"].ToString() + ApiUrl.IMPORT_TAX_JSON_DATA;
                }
                try
                {
                    client.UploadString(url, postData.ToString());
                }
                catch (Exception)
                {
                    throw;
                }

            }
        }

        public string FormatDate(string date)
        {
            DateTime tempDate = DateTime.Parse(date);
            try
            {
                string formattedDate = tempDate.AddDays(-1).ToString("yyyy-M-d");
                return formattedDate;
            }
            catch (Exception ex)
            {
                throw;
            }
        }

        decimal ToDecimal(object obj)
        {
            if (obj == null || Convert.IsDBNull(obj))
                return 0;

            try
            {
                return Convert.ToDecimal(obj);
            }
            catch
            {
                return 0;
            }
        }

    }
}
