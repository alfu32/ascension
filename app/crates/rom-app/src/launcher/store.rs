// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The Microsoft Store calls behind the tips (task 250), Windows only: prices, the purchase
//! dialog and fulfilment through `Windows.Services.Store.StoreContext`. Every call starts on the
//! launcher's UI thread (the purchase dialog needs its owner window there) and its result is
//! awaited on GPUI's foreground executor, so the window never blocks.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Services::Store::{StoreConsumableStatus, StoreContext, StorePurchaseStatus};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IInitializeWithWindow;
use windows::core::{GUID, HSTRING, Interface};
use windows_collections::IIterable;

use super::tips::{Answer, Pending};

/// The product kinds asked for: Partner Center's consumables (Store- and developer-managed)
/// and durables.
const KINDS: [&str; 3] = ["Consumable", "UnmanagedConsumable", "Durable"];

/// A Store context whose dialogs belong to the launcher window (a desktop program must name
/// the owner window through `IInitializeWithWindow`).
fn context(window: &Window) -> windows::core::Result<StoreContext> {
    let context = StoreContext::GetDefault()?;
    // The trait's method: `Window` has an inherent `window_handle` that names GPUI's handle.
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(handle) = handle.as_raw()
    {
        let initialize: IInitializeWithWindow = context.cast()?;
        // SAFETY: the handle is the launcher's own top-level window, alive on this thread.
        unsafe { initialize.Initialize(HWND(handle.hwnd.get() as *mut core::ffi::c_void))? };
    }
    Ok(context)
}

/// A WinRT list of strings.
fn strings<'a>(items: impl IntoIterator<Item = &'a str>) -> IIterable<HSTRING> {
    IIterable::from(items.into_iter().map(HSTRING::from).collect::<Vec<_>>())
}

/// Asks the Store for add-ons `ids`: `(Store ID, formatted price, product kind)` for each one it
/// returns; an add-on it does not know (or any failure) is left out.
pub(super) fn listings(
    window: &Window,
    ids: Vec<String>,
) -> Pending<Vec<(String, String, String)>> {
    let started = context(window).and_then(|context| {
        let query = context
            .GetStoreProductsAsync(&strings(KINDS), &strings(ids.iter().map(String::as_str)))?;
        Ok((context, query))
    });
    Box::pin(async move {
        let Ok((_context, query)) = started else {
            return Vec::new();
        };
        let Ok(products) = query.await.and_then(|result| result.Products()) else {
            return Vec::new();
        };
        ids.into_iter()
            .filter_map(|store_id| {
                let product = products.Lookup(&HSTRING::from(&store_id)).ok()?;
                let price = product
                    .Price()
                    .and_then(|price| price.FormattedPrice())
                    .map(|price| price.to_string_lossy())
                    .unwrap_or_default();
                let kind = product
                    .ProductKind()
                    .map(|kind| kind.to_string_lossy())
                    .unwrap_or_default();
                Some((store_id, price, kind))
            })
            .collect()
    })
}

/// Opens Microsoft's purchase dialog for add-on `id`, then fulfils it so it can be bought
/// again; `store_managed` says how (`fulfil`).
pub(super) fn purchase(window: &Window, id: String, store_managed: bool) -> Pending<Answer> {
    let store_id = HSTRING::from(&id);
    let started = context(window).and_then(|context| {
        let request = context.RequestPurchaseAsync(&store_id)?;
        Ok((context, request))
    });
    Box::pin(async move {
        let Ok((context, request)) = started else {
            return Answer::default();
        };
        let Ok(status) = request.await.and_then(|result| result.Status()) else {
            return Answer::default();
        };
        // Just bought, or bought earlier and never fulfilled (the Store refuses a new purchase
        // until it is): report it fulfilled now.
        let fulfilled = (status == StorePurchaseStatus::Succeeded
            || status == StorePurchaseStatus::AlreadyPurchased)
            && fulfil(&context, &store_id, store_managed)
                .await
                .unwrap_or(false);
        Answer {
            status: Some(status.0),
            fulfilled,
        }
    })
}

/// Reports add-on `id` fulfilled: a developer-managed consumable with quantity 1 (so it can be
/// bought again), a Store-managed one with its whole remaining balance (the tips unlock nothing).
async fn fulfil(
    context: &StoreContext,
    id: &HSTRING,
    store_managed: bool,
) -> windows::core::Result<bool> {
    let quantity = if store_managed {
        let balance = context.GetConsumableBalanceRemainingAsync(id)?.await?;
        if balance.Status()? != StoreConsumableStatus::Succeeded {
            return Ok(false);
        }
        balance.BalanceRemaining()?
    } else {
        1
    };
    if quantity == 0 {
        return Ok(true);
    }
    let done = context
        .ReportConsumableFulfillmentAsync(id, quantity, GUID::new()?)?
        .await?;
    Ok(done.Status()? == StoreConsumableStatus::Succeeded)
}
