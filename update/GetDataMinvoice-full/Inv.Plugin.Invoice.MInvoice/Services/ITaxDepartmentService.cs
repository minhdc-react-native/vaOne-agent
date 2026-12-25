using Newtonsoft.Json.Linq;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using System.Threading.Tasks;

namespace Inv.Plugin.Invoice.MInvoice.Services
{
    public interface ITaxDepartmentService
    {
        Task<JObject> Login(JObject parameters);
        Task<JObject> Query(JObject model);
        Task ImportData(JObject model);
        Task ImportJsonData(JObject model);
        Task EnqueueImportJsonData(JObject model);
        Task ImportJsonDataForOrg(JObject model, string orgCode, Action<int, string> onProgress = null);
        Task ImportTaxDeclaration(JObject model);
        Task<byte[]> ExportXml(JObject model);
        Task<byte[]> GetXml(string id);
        Task<JObject> GetCaptcha();
        Task<JObject> ImportXML(JObject model);
        Task<JObject> GetOriginalPdf(JObject model);
    }
}
