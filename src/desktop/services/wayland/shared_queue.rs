//! Bridge for hosts that already own the Wayland input event queue. The host
//! applies these operations in the same FIFO as input, not on a guest queue.
use super::NativeWaylandTransfer;
pub use smithay_client_toolkit::{
    data_device_manager::data_source::DataSourceData, globals::GlobalData,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle,
    backend::ObjectId,
    protocol::{
        wl_callback::WlCallback,
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_seat::WlSeat,
    },
};

pub use super::WaylandOfferData as OfferData;

pub trait TransferHost: Sized + 'static {
    fn enqueue_transfer(&mut self, event: impl FnOnce(&mut NativeWaylandTransfer) + 'static);
}

impl<D: TransferHost + Dispatch<WlDataDevice, u32> + Dispatch<WlDataOffer, OfferData>>
    Dispatch<WlDataDevice, u32, D> for NativeWaylandTransfer
{
    wayland_client::event_created_child!(D, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, OfferData::default())
    ]);

    fn event(
        host: &mut D,
        device: &WlDataDevice,
        event: wl_data_device::Event,
        id: &u32,
        conn: &Connection,
        _: &QueueHandle<D>,
    ) {
        let (device, id, conn) = (device.clone(), *id, conn.clone());
        host.enqueue_transfer(move |transfer| {
            transfer.state.data_device_event(&device, event, id, &conn)
        });
    }
}

impl<D: TransferHost + Dispatch<WlDataOffer, OfferData>> Dispatch<WlDataOffer, OfferData, D>
    for NativeWaylandTransfer
{
    fn event(
        host: &mut D,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &OfferData,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let data = data.clone();
        host.enqueue_transfer(move |_| data.apply(event));
    }
}

impl<D: TransferHost + Dispatch<WlDataSource, DataSourceData>>
    Dispatch<WlDataSource, DataSourceData, D> for NativeWaylandTransfer
{
    fn event(
        host: &mut D,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &DataSourceData,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let source = source.clone();
        host.enqueue_transfer(move |transfer| transfer.state.data_source_event(&source, event));
    }
}

impl<D: TransferHost + Dispatch<WlCallback, ObjectId>> Dispatch<WlCallback, ObjectId, D>
    for NativeWaylandTransfer
{
    fn event(
        host: &mut D,
        _: &WlCallback,
        _: <WlCallback as Proxy>::Event,
        source: &ObjectId,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        let source = source.clone();
        host.enqueue_transfer(move |transfer| transfer.state.selection_synced(&source));
    }
}

impl<D: TransferHost + Dispatch<WlDataDeviceManager, GlobalData>>
    Dispatch<WlDataDeviceManager, GlobalData, D> for NativeWaylandTransfer
{
    fn event(
        _: &mut D,
        _: &WlDataDeviceManager,
        _: <WlDataDeviceManager as Proxy>::Event,
        _: &GlobalData,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        unreachable!("wl_data_device_manager has no events");
    }
}

impl<D: TransferHost + Dispatch<WlSeat, u32>> Dispatch<WlSeat, u32, D> for NativeWaylandTransfer {
    fn event(
        _: &mut D,
        _: &WlSeat,
        _: <WlSeat as Proxy>::Event,
        _: &u32,
        _: &Connection,
        _: &QueueHandle<D>,
    ) {
        // The external host records input from its actual focused-seat proxies.
    }
}
