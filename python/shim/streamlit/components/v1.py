from umlip_engine.st_api import current_method as _m


def html(html, width=None, height=150, scrolling=False):
    return _m("iframe")(html, height=height)


def iframe(src, width=None, height=150, scrolling=False):
    return _m("iframe")(src, height=height)
