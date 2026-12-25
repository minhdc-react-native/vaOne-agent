using Autofac;
using Inv.Core.Configuration;
using Inv.Core.Infrastructure;
using Inv.Core.Infrastructure.DependencyManagement;
using Inv.Plugin.Invoice.MInvoice.Services;
using System;
using System.Collections.Generic;
using System.Linq;
using System.Web;
using Inv.Plugin.Invoice.MInvoice.Services.KiotViet;
using Inv.Plugin.Invoice.MInvoice.Services.VaPay;

namespace Inv.Plugin.Invoice.MInvoice
{
    public class DependencyRegistrar : IDependencyRegistrar
    {
        /// <summary>
        /// Register services and interfaces
        /// </summary>
        /// <param name="builder">Container builder</param>
        /// <param name="typeFinder">Type finder</param>
        /// <param name="config">Config</param>
        public virtual void Register(ContainerBuilder builder, ITypeFinder typeFinder, NopConfig config)
        {
            builder.RegisterType<HoaDonService>().As<IHoaDonService>().InstancePerLifetimeScope();
            builder.RegisterType<VacomInvoiceService>().As<IVacomInvoiceService>().InstancePerLifetimeScope();
            builder.RegisterType<TaxDepartmentService>().As<ITaxDepartmentService>().InstancePerLifetimeScope();
            builder.RegisterType<ConnectF2Service>().As<IConnectF2Service>().InstancePerLifetimeScope();
            builder.RegisterType<CustomerService>().As<ICustomerService>().InstancePerLifetimeScope();
            builder.RegisterType<ProductService>().As<IProductService>().InstancePerLifetimeScope();
            builder.RegisterType<UnitService>().As<IUnitService>().InstancePerLifetimeScope();
            builder.RegisterType<KiotInvoiceService>().As<IKiotInvoiceService>().InstancePerLifetimeScope();
            builder.RegisterType<KiotSettingService>().As<IKiotSettingService>().InstancePerLifetimeScope();
            builder.RegisterType<VaPayStatementService>().As<IVaPayStatementService>().InstancePerLifetimeScope();
        }

        /// <summary>
        /// Order of this dependency registrar implementation
        /// </summary>
        public int Order
        {
            get { return 1; }
        }
    }
}