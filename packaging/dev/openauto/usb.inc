    libusb_device_descriptor descriptor{};
    if (libusb_get_device_descriptor(dev, &descriptor) != 0)
        return LIBUSB_ERROR_NO_DEVICE;
    if (descriptor.idVendor != 0x18d1 ||
        (descriptor.idProduct != 0x2d00 && descriptor.idProduct != 0x2d01 &&
         descriptor.idProduct != 0x2d04 && descriptor.idProduct != 0x2d05)) {
        libusb_config_descriptor *config = nullptr;
        if (libusb_get_active_config_descriptor(dev, &config) != 0)
            return LIBUSB_ERROR_NOT_SUPPORTED;
        bool transfer = false;
        for (int i = 0; i < config->bNumInterfaces; ++i) {
            const auto &iface = config->interface[i];
            for (int j = 0; j < iface.num_altsetting; ++j) {
                const auto &alt = iface.altsetting[j];
                transfer |= alt.bInterfaceClass == LIBUSB_CLASS_PTP &&
                    alt.bInterfaceSubClass == 1 && alt.bInterfaceProtocol == 1;
            }
        }
        libusb_free_config_descriptor(config);
        if (!transfer) return LIBUSB_ERROR_NOT_SUPPORTED;
    }
