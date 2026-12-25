# IGetDataService Integration Guide

## Overview

`IGetDataService` is a common interface for data retrieval services that enables the unified `FormGetData` form to work with any data provider (Bkav, Viettel, MInvoice, KiotViet, etc.).

## Interface Definition

```csharp
public interface IGetDataService
{
    // Display properties
    string ProviderName { get; }    // e.g., "Bkav", "KiotViet"
    string DataTypeName { get; }    // e.g., "hóa đơn", "hàng hoá"

    // Core methods
    Task<bool> InitializeAsync();
    Task<DataPageResult> GetPageAsync(DateTime fromDate, DateTime toDate, int page);
    JObject MapToVacom(JObject item);
    bool ShouldInclude(JObject item);
    string GetItemDisplayName(JObject item);
    void Import(JObject postData);
}
```

---

## Implementation Steps

### Step 1: Create Service Class

```csharp
using Vacom.Client.Services;
using Vacom.Client.Core.Constant;

namespace Vacom.Client.Services.GetDataKiotViet
{
    public class GetDataKiotVietService : BaseClientService, IGetDataService
    {
        // Constructor with message/commandName pattern
        public GetDataKiotVietService(string message, string commandName)
        {
            // Parse parameters from message JSON
            JObject obj = JObject.Parse(message);
            // Initialize service properties...
        }
    }
}
```

### Step 2: Implement Properties

```csharp
public string ProviderName => "KiotViet";
public string DataTypeName => LabelConstant.DATA_TYPE_PRODUCT; // or create new constant
```

### Step 3: Implement InitializeAsync

Called once before fetching data. Use for login/authentication.

```csharp
public async Task<bool> InitializeAsync()
{
    // For services requiring login:
    return await LoginAsync();

    // For services without login:
    return Task.FromResult(true);
}
```

### Step 4: Implement GetPageAsync

Fetches one page of data. **Important:** Handle page index conversion if API uses different indexing.

```csharp
public async Task<DataPageResult> GetPageAsync(DateTime fromDate, DateTime toDate, int page)
{
    // NOTE: 'page' is 0-indexed from the form
    // If your API uses 1-indexed pages, add 1:
    var data = await FetchDataAsync(fromDate, toDate, page + 1);  // 1-indexed API
    // var data = await FetchDataAsync(fromDate, toDate, page);   // 0-indexed API

    return new DataPageResult
    {
        Items = data,
        HasMore = data != null && data.Count > 0,
        TotalCount = -1  // Set if known, used for progress bar
    };
}
```

### Step 5: Implement ShouldInclude

Quick filter check (avoid API calls here for performance).

```csharp
public bool ShouldInclude(JObject item)
{
    // Basic status check - no API calls for performance
    int status = item["status"]?.Value<int>() ?? 0;
    return status == 1 || status == 2;
}
```

### Step 6: Implement MapToVacom

Transform provider-specific data to Vacom format. Return `null` to skip item.

```csharp
public JObject MapToVacom(JObject item)
{
    // Complex validation that requires API calls can go here
    // Return null to skip this item
    if (!PassesComplexValidation(item))
    {
        return null;
    }

    var mapped = new JObject();
    mapped["code"] = item["productCode"];
    mapped["name"] = item["productName"];
    mapped["CheckType"] = "KiotViet";

    return mapped;
}
```

### Step 7: Implement GetItemDisplayName

Used for status display during processing.

```csharp
public string GetItemDisplayName(JObject item)
{
    string code = item["code"]?.ToString() ?? "";
    string name = item["name"]?.ToString() ?? "";
    return $"{code} - {name}";
}
```

### Step 8: Add to Project File

Add your service file to `Vacom.Client.Services.csproj`:

```xml
<Compile Include="GetDataKiotViet\GetDataKiotVietService.cs" />
```

---

## Add to SplashForm.cs

```csharp
// Add using
using Vacom.Client.Services.GetDataKiotViet;

// Add case in ReceiveMessage switch
case CommandName.GET_DATA_KIOTVIET:
    var kiotvietService = new GetDataKiotVietService(message, commandName);
    var frmKiotviet = new FormGetData(kiotvietService, message, commandName);
    // ... show dialog ...
    break;
```

---

## Add Label Constants (Optional)

If adding new data types, update `LabelConstant.cs`:

```csharp
public const string DATA_TYPE_PRODUCT = "hàng hoá";
public const string DATA_TYPE_CATEGORY = "nhóm hàng";
public const string DATA_TYPE_CUSTOMER = "khách hàng";
```

---

## Existing Implementations

| Service                  | Provider | Data Type | Page Index  |
| ------------------------ | -------- | --------- | ----------- |
| `GetDataBkavService`     | Bkav     | hóa đơn   | 1-indexed   |
| `GetDataViettelService`  | Viettel  | hóa đơn   | 0-indexed   |
| `GetDataMinvoiceService` | MInvoice | hóa đơn   | start/count |

---

## Key Files

- Interface: `Vacom.Client.Services/IGetDataService.cs`
- Form: `Vacom.Client.Forms/GetData/FormGetData.cs`
- Labels: `Vacom.Client.Core/Constant/LabelConstant.cs`
- Caller: `Vacom.Client.App/SplashForm.cs`
