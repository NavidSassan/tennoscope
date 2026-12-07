use std::{error::Error, sync::Arc, time::Duration};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, channel},
        calloop_wayland_source::WaylandSource,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use wayland_client::{
    Connection, QueueHandle,
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
};

use crate::{
    Update,
    model::{Frame, Output, Slot},
    render::{Image, Renderer},
    unix_now,
};

pub(crate) fn run(updates: channel::Channel<Update>) -> Result<(), Box<dyn Error>> {
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&conn)?;
    let qh = queue.handle();
    let mut events = EventLoop::<Window>::try_new()?;
    WaylandSource::new(conn, queue).insert(events.handle())?;
    events
        .handle()
        .insert_source(updates, |update, _, window| match update {
            channel::Event::Msg(Update::Frame(frame)) => {
                // A heartbeat refreshes the deadline without redrawing unchanged content.
                window.dirty |= match (&window.frame, &frame) {
                    (Some(a), Some(b)) => a.card != b.card || a.output != b.output,
                    (a, b) => a.is_some() != b.is_some(),
                };
                window.frame = frame;
            }
            channel::Event::Msg(Update::Stop) | channel::Event::Closed => window.stop = true,
        })?;
    let shm = Shm::bind(&globals, &qh)?;
    let mut window = Window {
        compositor: CompositorState::bind(&globals, &qh)?,
        shell: LayerShell::bind(&globals, &qh)?,
        outputs: OutputState::new(&globals, &qh),
        registry: RegistryState::new(&globals),
        pool: SlotPool::new(4, &shm)?,
        shm,
        renderer: None,
        layer: None,
        frame: None,
        dirty: false,
        stop: false,
    };
    while !window.stop {
        // Even a stuck feed read or IPC peer cannot leave an expired card on screen.
        let timeout = window
            .frame
            .as_ref()
            .map(|f| Duration::from_secs_f64((f.expires - unix_now()).clamp(0., 15.)));
        events.dispatch(timeout, &mut window)?;
        if window
            .frame
            .as_ref()
            .is_some_and(|f| f.expires <= unix_now())
        {
            window.frame = None;
            window.dirty = true;
        }
        if window.dirty && !window.stop {
            window.dirty = false;
            window.remap(&qh)?;
        }
    }
    Ok(())
}

struct Window {
    compositor: CompositorState,
    shell: LayerShell,
    outputs: OutputState,
    registry: RegistryState,
    shm: Shm,
    pool: SlotPool,
    renderer: Option<Renderer>,
    layer: Option<(LayerSurface, Option<Image>)>,
    frame: Option<Arc<Frame>>,
    dirty: bool,
    stop: bool,
}

impl Window {
    fn remap(&mut self, qh: &QueueHandle<Self>) -> Result<(), Box<dyn Error>> {
        // Unmap, rather than drawing a transparent surface, when the card is gone or moves.
        self.layer = None;
        let Some(frame) = &self.frame else {
            return Ok(());
        };
        let Some((output, info)) = self
            .outputs
            .outputs()
            .filter_map(|output| {
                let info = self.outputs.info(&output)?;
                match &frame.output {
                    Output::Named(name) if info.name.as_ref() != Some(name) => None,
                    _ => Some((output, info)),
                }
            })
            .next()
        else {
            return Ok(());
        };

        let scale = info.scale_factor.max(1);
        let size = info.logical_size.or_else(|| {
            let mode = info.modes.iter().find(|mode| mode.current)?;
            let (mut w, mut h) = mode.dimensions;
            use wl_output::Transform;
            if matches!(
                info.transform,
                Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
            ) {
                std::mem::swap(&mut w, &mut h);
            }
            Some((w / scale, h / scale))
        });
        let Some((width, height)) = size.filter(|&(w, h)| w > 1 && h > 1) else {
            return Ok(());
        };
        let slot = Slot::new(&frame.card.kind, &frame.card.surface, width, height);
        let image =
            self.renderer
                .get_or_insert_with(Renderer::new)
                .draw(&frame.card, slot, height, scale);

        let surface = self.compositor.create_surface(qh);
        let empty = Region::new(&self.compositor)?;
        surface.set_input_region(Some(empty.wl_region()));
        surface.set_buffer_scale(scale);
        let layer = self.shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("tennoscope-overlay"),
            Some(&output),
        );
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_exclusive_zone(-1);
        let mut anchor = if slot.top.is_some() {
            Anchor::TOP
        } else {
            Anchor::BOTTOM
        };
        if slot.left.is_some() {
            anchor |= Anchor::LEFT;
        }
        if slot.right.is_some() {
            anchor |= Anchor::RIGHT;
        }
        layer.set_anchor(anchor);
        layer.set_margin(
            slot.top.unwrap_or(0),
            slot.right.unwrap_or(0),
            slot.bottom.unwrap_or(0),
            slot.left.unwrap_or(0),
        );
        layer.set_size((image.width / scale) as u32, (image.height / scale) as u32);
        layer.commit(); // The compositor must configure the layer before we attach a buffer.
        self.layer = Some((layer, Some(image)));
        Ok(())
    }
}

impl LayerShellHandler for Window {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if self
            .layer
            .as_ref()
            .is_some_and(|(active, _)| active == layer)
        {
            self.layer = None;
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some((active, pending)) = self.layer.as_mut() else {
            return;
        };
        if active != layer
            || self.dirty
            || self.frame.as_ref().is_none_or(|f| f.expires <= unix_now())
        {
            return;
        }
        let Some(image) = pending.take() else { return };
        match self.pool.create_buffer(
            image.width,
            image.height,
            image.width * 4,
            wl_shm::Format::Argb8888,
        ) {
            Ok((buffer, bytes)) => {
                // SlotPool rounds allocations up for alignment; only copy the image bytes.
                bytes[..image.pixels.len()].copy_from_slice(&image.pixels);
                if buffer.attach_to(layer.wl_surface()).is_ok() {
                    layer
                        .wl_surface()
                        .damage_buffer(0, 0, image.width, image.height);
                    layer.commit();
                }
            }
            Err(error) => log::warn!("planner overlay drawer could not allocate a buffer: {error}"),
        }
    }
}

impl CompositorHandler for Window {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: i32,
    ) {
    }
    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Window {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.dirty = true;
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.dirty = true;
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.dirty = true;
    }
}

impl ShmHandler for Window {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Window {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_compositor!(Window);
delegate_layer!(Window);
delegate_output!(Window);
delegate_registry!(Window);
delegate_shm!(Window);
