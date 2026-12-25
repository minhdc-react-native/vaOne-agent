using Microsoft.AspNet.SignalR;
using Newtonsoft.Json.Linq;
using Vacom.Client.Core.Constant;
using Vacom.Client.Services.OriginalInvoice;

namespace Vacom.Client.Services.Signalr
{
    public class SignalrService
    {
        public static void ProcessCommand(string commandName, string message)
        {
            IHubContext context = GlobalHost.ConnectionManager.GetHubContext("FormHub");

            switch (commandName)
            {
                case CommandName.PRINT_VOUCHER:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.PRINT_REPORT:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.EXPORT_EXCEL_VOUCHER:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.EXPORT_EXCEL_REPORT:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.IMPORT_INVOICE_TAXDEPARTMENT:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.IMPORT_INVOICE_TAXDECLARATION:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.SIGN_DATA:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_MINVOICE:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_BKAV:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_VIETTEL:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_VIETINVOICE:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_KIOTVIET:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_KIOTVIET_PRODUCTS:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_KIOTVIET_CUSTOMERS:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_KIOTVIET_UNITS:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_DATA_KIOTVIET_INVOICES:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.CRM_SIGN_PDF:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.PUSH_INVOICE_AUTOSCAN:
                    context.Clients.All.postFormCommand(commandName, message);
                    break;
                case CommandName.GET_ORIGINAL_PDF:
                    OriginalPdfService.Start(message);
                    break;
            }
        }
    }
}
