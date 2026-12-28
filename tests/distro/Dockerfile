# Máy thử cho một bản Ubuntu: GNOME và máy chủ âm thanh mặc định của bản đó. Dùng qua tests/distro/run.sh.
ARG V
FROM ubuntu:${V}
ARG V
ENV DEBIAN_FRONTEND=noninteractive
RUN apt-get update && apt-get install -y --no-install-recommends \
      dbus dbus-x11 xvfb xauth xclip xdotool x11-utils x11-xserver-utils openbox pipewire pipewire-bin wireplumber pulseaudio-utils \
      gnome-shell gnome-settings-daemon gnome-session-bin gsettings-desktop-schemas dconf-gsettings-backend \
      xdg-desktop-portal xdg-desktop-portal-gnome xwayland \
      libglib2.0-bin python3 python3-gi python3-numpy gir1.2-glib-2.0 libvulkan1 mesa-vulkan-drivers vulkan-tools fontconfig fonts-dejavu-core procps \
      $([ "$V" = 22.04 ] && echo pulseaudio || echo pipewire-pulse)
RUN useradd -m -u 1000 t || usermod -l t -d /home/t -m "$(id -nu 1000)"; mkdir -p /tmp/.X11-unix && chmod 1777 /tmp/.X11-unix
RUN apt-get install -y --no-install-recommends yaru-theme-gnome-shell gnome-shell-extension-appindicator ffmpeg
