ARG BASE=ubuntu:22.04
FROM ${BASE}
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    dbus-x11 fonts-noto-cjk fonts-noto-color-emoji gnome-settings-daemon gnome-shell \
    ibus ibus-libpinyin ibus-mozc libgl1-mesa-dri libglx-mesa0 openbox \
    x11-utils xauth xdotool xvfb xwayland \
    && rm -rf /var/lib/apt/lists/*
