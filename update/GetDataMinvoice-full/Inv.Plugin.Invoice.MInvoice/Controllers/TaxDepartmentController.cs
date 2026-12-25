using Inv.Api.Framework.Controllers;
using Inv.Plugin.Invoice.MInvoice.Services;
using Newtonsoft.Json.Linq;
using System;
using System.Net;
using System.Net.Http;
using System.Net.Http.Headers;
using System.Threading.Tasks;
using System.Web.Http;

namespace Inv.Plugin.Invoice.MInvoice.Controllers
{
    public class TaxDepartmentController: BasePluginController
    {
        #region Fields
        private readonly ITaxDepartmentService _taxDepartmentService;
        #endregion
        #region Ctor
        public TaxDepartmentController(ITaxDepartmentService taxDepartmentService)
        {
            this._taxDepartmentService = taxDepartmentService;
        }
        #endregion
        #region Methods
        [HttpPost]
        [Route("TaxDepartment/Login")]
        public async Task<JObject> Login(JObject model)
        {
            return await _taxDepartmentService.Login(model);
        }
        [HttpPost]
        [Route("TaxDepartment/Query")]
        public async Task<JObject> Query(JObject model)
        {
            return await _taxDepartmentService.Query(model);
        }
        [HttpPost]
        [Route("TaxDepartment/ImportData")]
        [AllowAnonymous]
        public async Task ImportData(JObject model)
        {
            await _taxDepartmentService.ImportData(model);                
        }

        [HttpPost]
        [Route("TaxDepartment/ImportJsonData")]
        [AllowAnonymous]
        public async Task<HttpResponseMessage> ImportJsonData(JObject model)
        {
            try
            {
                await _taxDepartmentService.ImportJsonData(model);
                return Request.CreateResponse(HttpStatusCode.NoContent);
            }
            catch (Exception ex)
            {
                // Host ẩn chi tiết lỗi ("An error has occurred."), nên tự trả message + exception gốc.
                Exception root = ex.GetBaseException();
                return Request.CreateResponse(HttpStatusCode.InternalServerError, new JObject
                {
                    { "Message", ex.Message },
                    { "ExceptionType", root.GetType().FullName },
                    { "StackTrace", root.StackTrace }
                });
            }
        }

        // API thử nghiệm: giống ImportJsonData nhưng xử lý bất đồng bộ qua RabbitMQ (TaxDepartmentConsumer).
        // Trả 202 ngay; kết quả xem ở tiến trình TAX_IMPORT_JSON.
        [HttpPost]
        [Route("TaxDepartment/ImportJsonDataQueue")]
        [AllowAnonymous]
        public async Task<HttpResponseMessage> ImportJsonDataQueue(JObject model)
        {
            try
            {
                await _taxDepartmentService.EnqueueImportJsonData(model);
                return Request.CreateResponse(HttpStatusCode.Accepted, new JObject
                {
                    { "taskCode", TaxDepartmentConsumer.JOB_CODE },
                    { "message", "Đã đưa dữ liệu vào hàng đợi xử lý" }
                });
            }
            catch (Exception ex)
            {
                // RabitProducerService.EnsureJobNotRunningAsync từ chối khi job TAX_IMPORT_JSON của DVCS
                // còn đang chờ/chạy: không phải lỗi hệ thống, trả 409 để client đợi job trước xong.
                if (IsJobRunningException(ex))
                {
                    return Request.CreateResponse(HttpStatusCode.Conflict, new JObject
                    {
                        { "taskCode", TaxDepartmentConsumer.JOB_CODE },
                        { "message", "Tiến trình nhận hóa đơn của đơn vị đang chạy, vui lòng đợi tiến trình trước hoàn thành rồi thử lại" }
                    });
                }
                Exception root = ex.GetBaseException();
                return Request.CreateResponse(HttpStatusCode.InternalServerError, new JObject
                {
                    { "Message", ex.Message },
                    { "ExceptionType", root.GetType().FullName },
                    { "StackTrace", root.StackTrace }
                });
            }
        }

        [HttpPost]
        [Route("TaxDepartment/ImportTaxDeclaration")]
        [AllowAnonymous]
        public async Task ImportTaxDeclaration(JObject model)
        {
            await _taxDepartmentService.ImportTaxDeclaration(model);
        }

        [HttpPost]
        [Route("TaxDepartment/ExportXml")]
        public async Task<HttpResponseMessage> ExportXml(JObject model)
        {
            HttpResponseMessage response = Request.CreateResponse(HttpStatusCode.OK);
            byte[] bytes = await _taxDepartmentService.ExportXml(model);
            string contentType = "application/zip" ;
            string fileName = "invoice.zip";

            response.Content = new ByteArrayContent(bytes);
            response.Content.Headers.ContentDisposition = new ContentDispositionHeaderValue("attach");
            response.Content.Headers.ContentDisposition.FileName = fileName;
            response.Content.Headers.ContentType = new MediaTypeHeaderValue(contentType);
            response.Content.Headers.ContentLength = bytes.Length;

            return response;
        }
        [HttpGet]
        [Route("TaxDepartment/GetXml")]
        public async Task<HttpResponseMessage> GetXml(string id)
        {
            byte[] bytes = await _taxDepartmentService.GetXml(id);
            if (bytes == null)
            {
                return Request.CreateResponse(HttpStatusCode.NotFound);
            }

            HttpResponseMessage response = Request.CreateResponse(HttpStatusCode.OK);
            
            string contentType = "application/xml";
            string fileName = "invoice.xml";

            response.Content = new ByteArrayContent(bytes);
            response.Content.Headers.ContentDisposition = new ContentDispositionHeaderValue("attach");
            response.Content.Headers.ContentDisposition.FileName = fileName;
            response.Content.Headers.ContentType = new MediaTypeHeaderValue(contentType);
            response.Content.Headers.ContentLength = bytes.Length;

            return response;
        }
        // Body { id: HDon.id }. Returns application/pdf, or JSON { error, code, link, mstNban, maTraCuu } on failure.
        [HttpPost]
        [Route("TaxDepartment/GetOriginalPdf")]
        public async Task<HttpResponseMessage> GetOriginalPdf(JObject model)
        {
            JObject result = await _taxDepartmentService.GetOriginalPdf(model);
            if (result["pdf"] == null)
            {
                return Request.CreateResponse(HttpStatusCode.OK, result);
            }

            byte[] bytes = (byte[])result["pdf"];
            HttpResponseMessage response = Request.CreateResponse(HttpStatusCode.OK);
            response.Content = new ByteArrayContent(bytes);
            response.Content.Headers.ContentDisposition = new ContentDispositionHeaderValue("inline");
            response.Content.Headers.ContentDisposition.FileName = "invoice.pdf";
            response.Content.Headers.ContentType = new MediaTypeHeaderValue("application/pdf");
            response.Content.Headers.ContentLength = bytes.Length;
            return response;
        }
        [HttpGet]
        [Route("TaxDepartment/Captcha")]
        public async Task<JObject> GetCaptcha()
        {
            return await _taxDepartmentService.GetCaptcha();
        }

        [HttpPost]
        [Route("TaxDepartment/ImportXML")]
        [AllowAnonymous]
        public async Task<HttpResponseMessage> ImportXML()
        {
            JObject json = new JObject();
            JObject model = new JObject();
            if (!Request.Content.IsMimeMultipartContent())
            {
                throw new HttpResponseException(HttpStatusCode.UnsupportedMediaType);
            }

            byte[] bytes = null;
            string fileName = null;
            try
            {
                var filesReadToProvider = await Request.Content.ReadAsMultipartAsync();

                foreach (var stream in filesReadToProvider.Contents)
                {
                    if (stream.IsFormData())
                    {
                        var s = await stream.ReadAsFormDataAsync();
                    }
                    else
                    {
                        if (!string.IsNullOrEmpty(stream.Headers.ContentDisposition.FileName))
                        {
                            bytes = await stream.ReadAsByteArrayAsync();
                            fileName = stream.Headers.ContentDisposition.FileName.Replace("\"", "");
                        }
                        else
                        {
                            model.Add(stream.Headers.ContentDisposition.Name.ToString().Replace("\"", ""), await stream.ReadAsStringAsync());
                        }
                    }
                }
            }
            catch (System.Exception e)
            {
                json.Add("error", e.Message);
                //return Request.CreateErrorResponse(HttpStatusCode.InternalServerError, e);
                return Request.CreateResponse(HttpStatusCode.OK, json);
            }
            string base64String = Convert.ToBase64String(bytes);
            model.Add("xml", base64String);
            model.Add("tthai", 1);
            json = await _taxDepartmentService.ImportXML(model);
            return Request.CreateResponse(HttpStatusCode.OK, json);
        }
        #endregion

        // Inv.Services ném System.Exception thường, chỉ phân biệt được qua message.
        private const string JOB_RUNNING_MESSAGE = "Tiến trình này đang chạy";

        private static bool IsJobRunningException(Exception ex)
        {
            for (Exception e = ex; e != null; e = e.InnerException)
            {
                if (string.Equals(e.Message?.Trim(), JOB_RUNNING_MESSAGE, StringComparison.OrdinalIgnoreCase))
                    return true;
            }
            return false;
        }
    }
}