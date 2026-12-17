//! The browser's WebSocket as a `TextSocket` (wasm32 only). Events are queued by the JS
//! callbacks and handed out by `poll`, so the session stays single-threaded and sans-io.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use web_sys::{CloseEvent, Event, MessageEvent, WebSocket};

use crate::relay::{SocketEvent, TextSocket};

pub struct BrowserSocket {
    ws: WebSocket,
    inbox: Rc<RefCell<Vec<SocketEvent>>>,
    _on_open: Closure<dyn FnMut(Event)>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
    _on_error: Closure<dyn FnMut(Event)>,
}

impl BrowserSocket {
    pub fn connect(url: &str) -> Result<Self, JsValue> {
        let ws = WebSocket::new(url)?;
        let inbox: Rc<RefCell<Vec<SocketEvent>>> = Rc::default();
        let i = inbox.clone();
        let on_open = Closure::<dyn FnMut(Event)>::new(move |_| i.borrow_mut().push(SocketEvent::Open));
        let i = inbox.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            if let Some(t) = e.data().as_string() {
                i.borrow_mut().push(SocketEvent::Text(t));
            }
        });
        let i = inbox.clone();
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |_| i.borrow_mut().push(SocketEvent::Closed));
        let i = inbox.clone();
        let on_error = Closure::<dyn FnMut(Event)>::new(move |_| i.borrow_mut().push(SocketEvent::Closed));
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));
        ws.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        Ok(BrowserSocket { ws, inbox, _on_open: on_open, _on_message: on_message, _on_close: on_close, _on_error: on_error })
    }
}

impl TextSocket for BrowserSocket {
    fn send_text(&mut self, text: &str) {
        let _ = self.ws.send_with_str(text);
    }

    fn poll(&mut self, out: &mut Vec<SocketEvent>) {
        let mut q = self.inbox.borrow_mut();
        // onerror is followed by onclose: report the loss once.
        let mut closed = false;
        for e in q.drain(..) {
            if e == SocketEvent::Closed {
                if closed {
                    continue;
                }
                closed = true;
            }
            out.push(e);
        }
    }

    fn close(&mut self) {
        let _ = self.ws.close();
    }
}

impl Drop for BrowserSocket {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        self.ws.set_onerror(None);
        let _ = self.ws.close();
    }
}
