using Microsoft.AspNet.SignalR;

namespace Vacom.Client.Web.Hubs
{
    public class FormHub : Hub
    {
        public void PostMessage(string name, string message)
        {
            Clients.All.receiveMessage(name, message);
        }
    }
}
