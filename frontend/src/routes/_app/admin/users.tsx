import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { createFileRoute } from "@tanstack/react-router"
import { listUsers, removeUser, updateUser } from "@/client"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table"
import { requireAdminResource } from "@/features/sessions/guard"
import { errorMessage } from "@/features/sessions/hooks"
import { keys, toApiError } from "@/lib/api"

export const Route = createFileRoute("/_app/admin/users")({
  beforeLoad: async ({ context }) => {
    await requireAdminResource(context.queryClient, "users")
  },
  component: UsersScreen,
})

function UsersScreen() {
  const queryClient = useQueryClient()

  const users = useQuery({
    queryKey: keys.users,
    queryFn: async () => {
      try {
        const { data } = await listUsers({ throwOnError: true })

        return data?.data ?? []
      } catch (error) {
        throw toApiError(error)
      }
    },
  })

  const setRole = useMutation({
    mutationFn: async (input: { id: string; isAdmin: boolean }) => {
      await updateUser({
        path: { id: input.id },
        body: { is_admin: input.isAdmin },
        throwOnError: true,
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const remove = useMutation({
    mutationFn: async (id: string) => {
      await removeUser({ path: { id }, throwOnError: true })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: keys.users })
    },
  })

  const failure = setRole.error ?? remove.error

  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-xl font-semibold">Users</h1>

      {failure ? (
        <p role="alert" className="text-sm text-destructive">
          {errorMessage(failure)}
        </p>
      ) : null}

      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>Email</TableHead>
            <TableHead>Role</TableHead>
            <TableHead>2FA</TableHead>
            <TableHead />
          </TableRow>
        </TableHeader>
        <TableBody>
          {(users.data ?? []).map((user) => (
            <TableRow key={user.id}>
              <TableCell className="font-medium">{user.email}</TableCell>
              <TableCell>
                <Badge tone={user.is_admin ? "default" : "muted"}>
                  {user.is_admin ? "administrator" : "user"}
                </Badge>
              </TableCell>
              <TableCell>{user.two_factor_active ? "on" : "off"}</TableCell>
              <TableCell className="flex gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  disabled={setRole.isPending}
                  onClick={() =>
                    setRole.mutate({ id: user.id, isAdmin: !user.is_admin })
                  }
                >
                  {user.is_admin ? "Revoke admin" : "Make admin"}
                </Button>
                <Button
                  variant="destructive"
                  size="sm"
                  disabled={remove.isPending}
                  onClick={() => remove.mutate(user.id)}
                >
                  Remove
                </Button>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}
