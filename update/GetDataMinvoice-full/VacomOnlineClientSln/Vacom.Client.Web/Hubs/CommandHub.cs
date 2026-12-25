using Microsoft.AspNet.SignalR;
using Vacom.Client.Services.Signalr;

namespace Vacom.Client.Web.Hubs
{
    public class CommandHub : Hub
    {
        public void PostCommand(string name, string message)
        {
            SignalrService.ProcessCommand(name, message);
        }
    }
}
