using System.Net;
using System.Text;

namespace Vacom.Client.Services
{
    public abstract class BaseClientService
    {
        public string Host { get; set; }
        public string Token { get; set; }
        public string Language { get; set; }
        public string Dvcs { get; set; }
        public string Nam { get; set; }
        public string User_Agent { get; set; }
        public string PrintName { get; set; }
        public short copie { get; set; }
        public WebClient GetWebClient(string contentType)
        {
            WebClient client = new WebClient();
            
            client.Encoding = Encoding.UTF8;
            client.Headers.Add(HttpRequestHeader.Authorization, this.Token);

            if (string.IsNullOrEmpty(contentType))
            {
                client.Headers.Add(HttpRequestHeader.ContentType, "application/json");
            }

            return client;
        }
    }
}
