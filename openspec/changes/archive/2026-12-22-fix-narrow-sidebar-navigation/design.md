## Context

`SidebarNav` is a horizontal, scrollable row below the `md` breakpoint. `SidebarGroup` had no narrow layout, so its open list set the height of the row, and centered alignment put the category buttons in the middle of the gap.

## Goals / Non-Goals

**Goals:** keep the narrow navigation one row tall with every link reachable.

**Non-Goals:** a drawer or menu button, and any desktop change.

## Decisions

Below `md`, the group lays out as a row and its links follow the button inline. A closed category leaves the layout instead of animating, because the height transition has no meaning in a row. A drawer was rejected: it adds a control, focus handling, and a second navigation pattern to fix a layout defect.

The regression test is an E2E check, because jsdom does not compute layout.

## Risks / Trade-offs

With several categories open the row gets long. It already scrolls, and any category can be closed.
