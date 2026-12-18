//! A fresh WebView2 instance on a dedicated STA. No application window or IPC bridge.
use std::{cell::Cell, sync::mpsc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: this is a top-level window owned by the preview thread.
    unsafe {
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

fn environment(path: &std::path::Path) -> Result<ICoreWebView2Environment> {
    let dir = HSTRING::from(path.as_os_str());
    let options: ICoreWebView2EnvironmentOptions = CoreWebView2EnvironmentOptions::default().into();
    // A dead proxy is a second barrier behind CSP and request interception.
    unsafe {
        options.SetAdditionalBrowserArguments(w!("--disable-background-networking --disable-sync --no-first-run --force-webrtc-ip-handling-policy=disable_non_proxied_udp --proxy-server=127.0.0.1:9 --proxy-bypass-list=<-loopback>"))?;
    }
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            Ok(CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &dir,
                &options,
                &handler,
            )?)
        }),
        Box::new(move |hr, env| {
            hr?;
            let _ = tx.send(env);
            Ok(())
        }),
    )?;
    rx.recv().ok().flatten().ok_or(Error::TaskCanceled)
}

fn controller(env: &ICoreWebView2Environment, window: HWND) -> Result<ICoreWebView2Controller> {
    let env = env.cast::<ICoreWebView2Environment10>()?;
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| unsafe {
            let options = env.CreateCoreWebView2ControllerOptions()?;
            options.SetIsInPrivateModeEnabled(true)?;
            Ok(env.CreateCoreWebView2ControllerWithOptions(window, &options, &handler)?)
        }),
        Box::new(move |hr, controller| {
            hr?;
            let _ = tx.send(controller);
            Ok(())
        }),
    )?;
    rx.recv().ok().flatten().ok_or(Error::TaskCanceled)
}

fn restrict(env: &ICoreWebView2Environment, view: &ICoreWebView2) -> Result<()> {
    // All handlers live for this controller's lifetime. Fail closed if a required
    // interface is unavailable, before passing the template to the renderer.
    unsafe {
        let settings = view.Settings()?;
        settings.SetAreHostObjectsAllowed(false)?;
        settings.SetIsWebMessageEnabled(false)?;
        settings.SetAreDefaultScriptDialogsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        settings
            .cast::<ICoreWebView2Settings3>()?
            .SetAreBrowserAcceleratorKeysEnabled(false)?;
        let form = settings.cast::<ICoreWebView2Settings4>()?;
        form.SetIsGeneralAutofillEnabled(false)?;
        form.SetIsPasswordAutosaveEnabled(false)?;
        let mut token = 0;
        let first = Cell::new(true);
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    if !first.replace(false) {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_FrameNavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_PermissionRequested(
            &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.cast::<ICoreWebView2_18>()?
            .add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
        view.cast::<ICoreWebView2_22>()?
            .AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        let denied = env.CreateWebResourceResponse(
            None,
            403,
            w!("Forbidden"),
            w!("Cache-Control: no-store"),
        )?;
        view.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                if let Some(args) = args {
                    args.SetResponse(&denied)?;
                }
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

fn bounds(hwnd: HWND, controller: &ICoreWebView2Controller) -> Result<()> {
    let mut bounds = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut bounds)?;
        let mut current = RECT::default();
        controller.Bounds(&mut current)?;
        if current != bounds {
            controller.SetBounds(bounds)?;
        }
    }
    Ok(())
}

pub(super) fn run(page: &str) -> Result<()> {
    preview(page, |hwnd, controller, _| {
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let mut msg = MSG::default();
            loop {
                match GetMessageW(&mut msg, None, 0, 0).0 {
                    -1 => return Err(windows::core::Error::from_thread().into()),
                    0 => break,
                    _ => {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                        if IsWindow(Some(hwnd)).as_bool() {
                            bounds(hwnd, controller)?;
                        }
                    }
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
fn evaluate(page: &str, expression: &'static str) -> Result<String> {
    let mut result = String::new();
    preview(page, |_, _, view| unsafe {
        let (tx, rx) = mpsc::channel();
        let mut token = 0;
        view.add_NavigationCompleted(
            &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                let _ = tx.send(());
                Ok(())
            })),
            &mut token,
        )?;
        wait_with_pump(rx)?;
        let (tx, rx) = mpsc::channel();
        let instance = view.clone();
        ExecuteScriptCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                Ok(instance.ExecuteScript(&HSTRING::from(expression), &handler)?)
            }),
            Box::new(move |hr, text| {
                hr?;
                let _ = tx.send(text);
                Ok(())
            }),
        )?;
        result = rx.recv().map_err(|_| Error::TaskCanceled)?;
        Ok(())
    })?;
    Ok(result)
}

#[test]
#[ignore = "Requires an installed WebView2 runtime"]
fn renders_verified_javascript_and_stylesheets() {
    let dir = tempfile::tempdir().unwrap();
    let script = b"window.plotValue = value=>value*2";
    let css = b"p { color: rgb(3, 5, 7) }";
    let mut list = Vec::new();
    for (name, bytes) in [
        ("plot.js", script.as_slice()),
        ("chart.css", css.as_slice()),
    ] {
        use sha2::Digest;
        std::fs::write(dir.path().join(name), bytes).unwrap();
        list.push(serde_json::json!({"url":format!("https://example.test/{name}"),"file":name,"sha256":format!("{:x}",sha2::Sha256::digest(bytes))}));
    }
    let file = dir.path().join("assets.json");
    std::fs::write(&file, serde_json::to_string(&list).unwrap()).unwrap();
    let bundle = super::assets::load(&file).unwrap();
    let tpl = r#"<link rel="stylesheet" href="https://example.test/chart.css">
    <p>Result</p><script src="https://example.test/plot.js"></script>
    <script>window.result=plotValue(21)</script>"#;
    let page = super::document(&serde_json::json!({"template":tpl}), tpl, &bundle).unwrap();
    let result = evaluate(
        &page,
        "[window.result,getComputedStyle(document.querySelector('p')).color]",
    )
    .unwrap();
    assert_eq!(result, r#"[42,"rgb(3, 5, 7)"]"#);
}

#[test]
#[ignore = "Requires WebView2 and RUSTSOMNIA_TEST_CHART_JS with the documented Chart.js UMD bundle"]
fn renders_chart_js_from_the_documented_manifest() {
    let path = std::env::var_os("RUSTSOMNIA_TEST_CHART_JS").expect("Chart.js fixture");
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("chart.umd.min.js");
    std::fs::copy(path, target).unwrap();
    let file = dir.path().join("assets.json");
    std::fs::write(&file,r#"[{"url":"https://cdn.jsdelivr.net/npm/chart.js@4.6.3/dist/chart.umd.min.js","file":"chart.umd.min.js","sha256":"aa7281a46b2bee72d57d87f710ff7d4e085b6c44681b0eb79556dd2513c96ea8"}]"#).unwrap();
    let bundle = super::assets::load(&file).unwrap();
    let tpl = r#"<canvas id="chart" width="360" height="180"></canvas>
    <script src="https://cdn.jsdelivr.net/npm/chart.js@4.6.3/dist/chart.umd.min.js"></script>
    <script>pm.getData((err,data)=>{window.graph=new Chart(document.getElementById('chart'),{
        type:'bar',options:{animation:false,responsive:false},data:{labels:['Tea','Coffee'],datasets:[{data}]}
    })})</script>"#;
    let page = super::document(
        &serde_json::json!({"template":tpl,"data":[18,27]}),
        tpl,
        &bundle,
    )
    .unwrap();
    let result = evaluate(
        &page,
        "window.graph.getDatasetMeta(0).data.map(bar=>bar.height>0)",
    )
    .unwrap();
    assert_eq!(result, "[true,true]");
}

#[test]
#[ignore = "Requires an installed WebView2 runtime"]
fn blocks_unknown_library_before_the_next_script() {
    let tpl =
        r#"<script src="https://example.test/chart.js"></script><script>window.ran=true</script>"#;
    let page = super::document(
        &serde_json::json!({"template":tpl}),
        tpl,
        &super::assets::Bundle::new(),
    )
    .unwrap();
    let result = evaluate(
        &page,
        "!window.ran && document.body.textContent.includes('Missing script')",
    )
    .unwrap();
    assert_eq!(result, "true");
}

#[test]
#[ignore = "Requires an installed WebView2 runtime"]
fn renders_canvas_css_and_data_in_a_hidden_control() {
    let template = r#"<style>.chart { display:grid; grid-template-columns: 2rem 1fr; color:rgb(8, 41, 90) }</style>
    <div class="chart"><canvas width="4" height="4"></canvas>{{{extra}}}</div>
    <script>pm.getData((err,data)=>{
        const ctx=document.querySelector('canvas').getContext('2d')
        ctx.fillStyle=data.color
        ctx.fillRect(0,0,4,4)
    })</script>"#;
    let extra =
        r#"<script>window.injected=true</script><img src="data:," onerror="window.injected=true">"#;
    let page = super::document(
        &serde_json::json!({"template":template,"data":{"color":"rgb(4,5,6)"}}),
        &template.replace("{{{extra}}}", extra),
        &super::assets::Bundle::new(),
    )
    .unwrap();
    let result=evaluate(&page,r#"(()=>{
        const css=getComputedStyle(document.querySelector('.chart'))
        const ctx=document.querySelector('canvas').getContext('2d')
        return [css.display,css.color,...ctx.getImageData(0,0,1,1).data,!!window.injected,typeof window.process]
    })()"#).unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&result).unwrap(),
        serde_json::json!(["grid", "rgb(8, 41, 90)", 4, 5, 6, 255, false, "undefined"])
    );
}

fn preview(
    page: &str,
    body: impl FnOnce(HWND, &ICoreWebView2Controller, &ICoreWebView2) -> Result<()>,
) -> Result<()> {
    let profile = tempfile::tempdir().map_err(|_| Error::TaskCanceled)?;
    // SAFETY: COM, the window and all callbacks stay on this worker thread.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _ = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let name = HSTRING::from(format!(
            "RustSomniaPreview{}",
            uuid::Uuid::new_v4().simple()
        ));
        let class = PCWSTR(name.as_ptr());
        let instance = HINSTANCE(GetModuleHandleW(None)?.0);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: class,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(windows::core::Error::from_thread().into());
        }
        let hwnd = CreateWindowExW(
            Default::default(),
            class,
            w!("RustSomnia HTML preview"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            980,
            720,
            None,
            None,
            Some(instance),
            None,
        )?;
        let result = (|| {
            let env = environment(profile.path())?;
            let controller = controller(&env, hwnd)?;
            controller
                .cast::<ICoreWebView2Controller4>()?
                .SetAllowExternalDrop(false)?;
            bounds(hwnd, &controller)?;
            controller.SetIsVisible(true)?;
            let view = controller.CoreWebView2()?;
            restrict(&env, &view)?;
            view.NavigateToString(&HSTRING::from(page))?;
            let result = body(hwnd, &controller, &view);
            controller.Close()?;
            result
        })();
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        let _ = UnregisterClassW(class, Some(instance));
        CoUninitialize();
        result
    }
}
