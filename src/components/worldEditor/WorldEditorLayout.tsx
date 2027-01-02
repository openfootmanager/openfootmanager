interface WorldEditorLayoutProps {
  topBar: React.ReactNode;
  sidebar: React.ReactNode;
  /** null = hidden (Metadata spans full content width) */
  listPanel: React.ReactNode | null;
  /** The list is a table with more columns to show where the window has room for them. */
  wideList?: boolean;
  formPanel: React.ReactNode;
}

export function WorldEditorLayout({
  topBar,
  sidebar,
  listPanel,
  wideList = false,
  formPanel,
}: WorldEditorLayoutProps) {
  return (
    <div className="flex flex-col h-screen bg-gray-50 dark:bg-navy-900 overflow-hidden">
      {topBar}

      <div className="@container flex flex-1 overflow-hidden">
        {/* Col 1: sidebar nav */}
        <div className="w-52 flex-shrink-0 border-r border-gray-200 dark:border-navy-700 bg-white dark:bg-navy-800 overflow-hidden flex flex-col">
          {sidebar}
        </div>

        {/* Col 2: entity list (hidden for Metadata) */}
        {listPanel !== null && (
          // 77rem keeps the form at 34rem or more beside the sidebar and a 30rem table.
          <div
            className={`w-72 ${wideList ? "@min-[77rem]:w-[30rem]" : ""} flex-shrink-0 border-r border-gray-200 dark:border-navy-700 bg-white dark:bg-navy-800 overflow-hidden flex flex-col`}
          >
            {listPanel}
          </div>
        )}

        {/* Col 3: form panel (spans full width when list is hidden). A container, so a form can lay
            itself out by the room this column has. */}
        <div className="@container flex-1 overflow-y-auto scrollbar-thin p-6">{formPanel}</div>
      </div>
    </div>
  );
}
